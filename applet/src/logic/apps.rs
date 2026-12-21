use crate::{
    config::{AppletConfig, RecentApplication},
    logic::custom_categories,
    model::{application_category::ApplicationCategory, application_entry::ApplicationEntry},
};
use std::{collections::HashMap, string::String, sync::Arc};

use cached::{proc_macro::cached, UnboundCache};
use cosmic_app_list_config::AppListConfig;
use futures::channel::mpsc::Sender;
use fuzzy_matcher::{skim::SkimMatcherV2, FuzzyMatcher};
use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};

use cosmic::{
    iced::{stream, Subscription},
    iced::futures::{self, SinkExt},
};
use notify::{Config, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::fmt::Debug;
use tokio::sync::mpsc;

#[cached(
    name = "APPS_CACHE",
    ty = "UnboundCache<(), Vec<Arc<ApplicationEntry>>>",
    create = "{ UnboundCache::new() }"
)]
pub fn load_apps() -> Vec<Arc<ApplicationEntry>> {
    log::info!("Loading applications");
    let locale = std::env::var("LANG")
        .ok()
        .and_then(|l| l.split(".").next().map(str::to_string));
    let mut all_entries: Vec<Arc<ApplicationEntry>> =
        cosmic::desktop::load_applications(locale.as_slice(), false, None)
            .into_iter()
            .map(Into::into)
            .map(Arc::new)
            .collect();
    all_entries.sort_by_cached_key(|a| a.name.to_lowercase());

    log::info!("Applications fetched");
    all_entries
}

/// Strip diacritics (accents) from a string using NFD decomposition
///
/// WMDE: also folds case and the apostrophe. The fuzzy matcher folds ASCII case only, so
/// Cyrillic never matched across case ("монітор" missed "Монітор"), and the ua layout types an
/// ASCII apostrophe where our Ukrainian strings carry U+02BC.
fn strip_diacritics(s: &str) -> String {
    s.nfd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .map(|c| if c == '\'' || c == '\u{2019}' { '\u{2BC}' } else { c })
        .collect()
}

pub fn load_filtered_apps(filter: String) -> Vec<Arc<ApplicationEntry>> {
    filter_apps(load_apps(), &filter)
}

/// WMDE: what Enter starts when no tile is selected: the first result for the text in the
/// search field, nothing for a blank one. It searches again instead of taking the first tile:
/// the results come from another thread, and right after typing the tiles can still be those of
/// the text before.
pub fn first_result(filter: &str) -> Option<Arc<ApplicationEntry>> {
    first_match(load_apps(), filter)
}

fn first_match(apps: Vec<Arc<ApplicationEntry>>, filter: &str) -> Option<Arc<ApplicationEntry>> {
    if filter.trim().is_empty() {
        return None;
    }
    filter_apps(apps, filter).into_iter().next()
}

fn filter_apps(apps: Vec<Arc<ApplicationEntry>>, filter: &str) -> Vec<Arc<ApplicationEntry>> {
    // If filter is empty, return all apps unsorted
    if filter.is_empty() {
        return apps;
    }

    let matcher = SkimMatcherV2::default();
    // Strip diacritics from filter to match accented characters
    let normalized_filter = strip_diacritics(filter);

    let mut scored: Vec<(i64, Arc<ApplicationEntry>)> = apps
        .into_iter()
        .filter_map(|app| {
            // Strip diacritics from app fields for comparison
            let name_normalized = strip_diacritics(&app.name);
            let generic_name_normalized = app.generic_name.as_ref().map(|s| strip_diacritics(s));
            let comment_normalized = app.comment.as_ref().map(|s| strip_diacritics(s));

            // Match against the normalized name
            let name_score = matcher.fuzzy_match(&name_normalized, &normalized_filter);

            // Match against the normalized generic name
            let generic_name_score = generic_name_normalized
                .as_ref()
                .and_then(|d| matcher.fuzzy_match(d, &normalized_filter))
                .map(|x| x - 2); // penalize generic_name by 2

            // Match against the normalized comment
            let comment_score = comment_normalized
                .as_ref()
                .and_then(|d| matcher.fuzzy_match(d, &normalized_filter))
                .map(|x| x - 5); // penalize comment by 5

            // WMDE: match each keyword on its own, so a match never spans two of them, and
            // weigh them like the comment
            let keywords_score = app
                .keywords
                .iter()
                .filter_map(|k| matcher.fuzzy_match(&strip_diacritics(k), &normalized_filter))
                .max()
                .map(|x| x - 5);

            // Take the best score from all fields
            let final_score = name_score
                .max(comment_score)
                .max(generic_name_score)
                .max(keywords_score);

            final_score.map(|score| (score, app))
        })
        .collect();

    // Highest score first; WMDE: equal ones stay in the order of their names
    scored.sort_by_key(|(score, _)| std::cmp::Reverse(*score));

    scored.into_iter().map(|(_, app)| app).collect()
}

pub fn load_app_categories() -> Vec<ApplicationCategory> {
    log::info!("Loading app categories...");
    let all_apps = load_apps();

    // Define all app categories
    let apps_categories = [
        ApplicationCategory::ALL,
        ApplicationCategory::RECENTLY_USED,
        ApplicationCategory::AUDIO,
        ApplicationCategory::VIDEO,
        ApplicationCategory::DEVELOPMENT,
        ApplicationCategory::GAMES,
        ApplicationCategory::GRAPHICS,
        ApplicationCategory::NETWORK,
        ApplicationCategory::OFFICE,
        ApplicationCategory::SCIENCE,
        ApplicationCategory::SETTINGS,
        ApplicationCategory::SYSTEM,
        ApplicationCategory::UTILITY,
    ];

    // Load custom categories created by applications like Wine or Citrix
    let custom_categories = custom_categories::load_custom_categories();

    // Filter only available ones
    apps_categories
        .into_iter()
        .chain(custom_categories)
        .filter(|x| x.permanent || all_apps.iter().any(|app| x.matches(app)))
        .collect()
}

pub fn get_recent_applications() -> Vec<Arc<ApplicationEntry>> {
    log::info!("Loading recent applications...");
    let mut recent_applications: Vec<RecentApplication> =
        AppletConfig::config().recent_applications;
    let all_applications_entries: HashMap<String, Arc<ApplicationEntry>> = load_apps()
        .into_iter()
        .map(|app| (app.id.clone(), app))
        .collect();

    recent_applications.sort_by(|a, b| b.launch_count.cmp(&a.launch_count));
    recent_applications
        .iter()
        .take(15) // take only first 15 recent entries, not to clutter the list
        .filter_map(|app| all_applications_entries.get(&app.app_id).cloned())
        .collect()
}

pub fn get_apps_of_category(category: ApplicationCategory) -> Vec<Arc<ApplicationEntry>> {
    log::info!("Getting apps of category: {}", category.mime_name);
    if category == ApplicationCategory::ALL {
        load_apps()
    } else if category == ApplicationCategory::RECENTLY_USED {
        get_recent_applications()
    } else {
        load_apps()
            .into_iter()
            .filter(|app| category.matches(app))
            .collect()
    }
}

#[derive(Debug, Clone, Copy)]
pub enum Event {
    Changed,
}

pub fn desktop_files() -> cosmic::iced::Subscription<Event> {
    Subscription::run(|| 
        stream::channel(50, move |mut output: Sender<Event>| async move {
            let handle = tokio::runtime::Handle::current();
            let (tx, mut rx) = mpsc::channel(4);
            let mut last_update = std::time::Instant::now();

            // Automatically select the best implementation for your platform.
            // You can also access each implementation directly e.g. INotifyWatcher.
            let watcher = RecommendedWatcher::new(
                move |res: Result<notify::Event, notify::Error>| {
                    if let Ok(event) = res {
                        match event.kind {
                            EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_) => {
                                let now = std::time::Instant::now();
                                if now.duration_since(last_update).as_secs() > 3 {
                                    _ = handle.block_on(tx.send(()));
                                    last_update = now;
                                }
                            }

                            _ => (),
                        }
                    }
                },
                Config::default(),
            );

            if let Ok(mut watcher) = watcher {
                for path in cosmic::desktop::fde::default_paths() {
                    let _ = watcher.watch(path.as_ref(), RecursiveMode::Recursive);
                }

                while rx.recv().await.is_some() {
                    _ = output.send(Event::Changed).await;
                }
            }

            futures::future::pending().await
        }),
    )
}

pub fn is_app_in_favorites(app: &ApplicationEntry, config: &AppListConfig) -> bool {
    config.favorites.iter().any(|app_id| app.id.eq(app_id))
}

#[cfg(test)]
mod tests {
    use super::{first_match, strip_diacritics};
    use crate::model::application_entry::ApplicationEntry;
    use std::sync::Arc;

    fn app(name: &str, keywords: &[&str]) -> Arc<ApplicationEntry> {
        Arc::new(ApplicationEntry {
            name: name.into(),
            generic_name: None,
            id: name.to_lowercase(),
            desktop_file_id: String::new(),
            icon: None,
            comment: None,
            keywords: keywords.iter().map(|k| (*k).into()).collect(),
            exec: None,
            category: Vec::new(),
            is_terminal: false,
            item_id: cosmic::widget::Id::unique(),
            desktop_actions: Vec::new(),
        })
    }

    /// Enter with no tile selected.
    #[test]
    fn enter_starts_the_best_match() {
        let apps = vec![
            app("Activity Monitor", &["htop"]),
            app("Files", &[]),
            app("Htop", &["process"]),
        ];
        let first = |filter| first_match(apps.clone(), filter).map(|app| app.name.clone());
        assert_eq!(first("htop").as_deref(), Some("Htop"));
        assert_eq!(first("fil").as_deref(), Some("Files"));
        assert_eq!(first("no such program"), None);
    }

    #[test]
    fn enter_starts_nothing_for_a_blank_search() {
        let apps = vec![app("Files", &[])];
        assert!(first_match(apps.clone(), "").is_none());
        assert!(first_match(apps, "  ").is_none());
    }

    #[test]
    fn equal_matches_keep_the_order_of_their_names() {
        let apps = vec![
            app("Notes A", &[]),
            app("Notes B", &[]),
            app("Notes C", &[]),
        ];
        assert_eq!(first_match(apps, "notes").unwrap().name, "Notes A");
    }

    #[test]
    fn search_folds_cyrillic_case_and_the_apostrophe() {
        assert_eq!(strip_diacritics("Монітор"), strip_diacritics("монітор"));
        assert_eq!(strip_diacritics("Памʼять"), strip_diacritics("пам'ять"));
        assert_eq!(strip_diacritics("Пам’ять"), strip_diacritics("пам'ять"));
        assert_eq!(strip_diacritics("WMDE"), "wmde");
    }
}
