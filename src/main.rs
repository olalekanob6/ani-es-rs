use anyhow::{Context, Result};
use clap::{Parser, Subcommand, ValueEnum};
use reqwest::blocking::Client;
use std::io::Write;

use ani_es_rs::{
    add_watchlist_for_provider, color, ensure_entry_provider, fetch_anime_detail_with_provider,
    fetch_video_source_with_provider, info, init as init_logger, load_history, load_watchlist,
    mark_status, migrate_legacy_db_if_exists,
    models::AnimeSearchResult,
    play_video, play_video_with_track_menu, prompt_search,
    providers::{AnimeAv1Provider, AnimeProvider, JkanimeProvider},
    remove_watchlist, save_history,
    scraper::search_anime_cached_with_provider,
    select_episode, select_from_list, select_post_episode_action, set_color_enabled, Config,
    HistoryMap, ScraperCache, WatchlistStatus, BOLD, CYAN, GREEN, RED, YELLOW,
};

#[derive(Clone, Copy, Debug, ValueEnum)]
enum ProviderChoice {
    Jkanime,
    #[value(name = "animeav1")]
    AnimeAv1,
}

#[derive(Parser, Debug)]
#[command(author, version, about = "Ver anime en español desde la terminal", long_about = None)]
struct Args {
    /// Consulta de búsqueda de anime
    query: Option<String>,

    /// Continuar el último anime visto
    #[arg(short, long)]
    r#continue: bool,

    /// Episodio a reproducir (modo non-interactive)
    #[arg(long)]
    episode: Option<u32>,

    /// Desactivar interfaz interactiva fzf
    #[arg(long)]
    no_fzf: bool,

    /// Reproducir automáticamente todos los episodios
    #[arg(long)]
    auto_next: bool,

    /// Proveedor de anime
    #[arg(long, value_enum, default_value = "jkanime", global = true)]
    provider: ProviderChoice,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Gestiona tu lista de anime para ver
    Watchlist {
        #[command(subcommand)]
        action: WatchlistAction,
    },
    /// Gestiona el historial de episodios vistos
    History {
        /// Borra todo el historial (pide confirmación)
        #[arg(long)]
        clear: bool,
    },
    /// Comprueba e instala actualizaciones desde GitHub Releases
    Update {
        /// Solo comprobar; no instala ni solicita confirmación
        #[arg(long)]
        check: bool,
        /// Aceptar instalación explícitamente (automatización)
        #[arg(long)]
        yes: bool,
    },
    /// Comprueba dependencias locales
    Doctor,
}

#[derive(Subcommand, Debug)]
enum WatchlistAction {
    /// Añade un anime a la watchlist
    Add { title: String },
    /// Elimina un anime de la watchlist
    Remove { title: String },
    /// Muestra la watchlist
    List,
    /// Marca como "viendo"
    MarkWatching { title: String },
    /// Marca como "completado"
    MarkCompleted { title: String },
    /// Marca como "planeado"
    MarkPlanned { title: String },
}

fn create_provider(choice: ProviderChoice, timeout_seconds: u64) -> Box<dyn AnimeProvider> {
    match choice {
        ProviderChoice::Jkanime => {
            Box::new(JkanimeProvider::new().with_source_timeout(timeout_seconds))
        }
        ProviderChoice::AnimeAv1 => Box::new(AnimeAv1Provider::new()),
    }
}

fn provider_choice_from_menu(label: &str) -> Option<ProviderChoice> {
    match label {
        "JKAnime" => Some(ProviderChoice::Jkanime),
        "AnimeAV1" => Some(ProviderChoice::AnimeAv1),
        _ => None,
    }
}

fn provider_display_name(choice: ProviderChoice) -> &'static str {
    match choice {
        ProviderChoice::Jkanime => "JKAnime",
        ProviderChoice::AnimeAv1 => "AnimeAV1",
    }
}

fn main() -> Result<()> {
    let args = Args::parse();
    if let Some(Commands::Update { check, yes }) = args.command.as_ref() {
        return ani_es_rs::update::run(*check, *yes);
    }
    if matches!(args.command.as_ref(), Some(Commands::Doctor)) {
        return ani_es_rs::doctor::run();
    }
    let config = Config::load_checked()?;
    let provider = create_provider(args.provider, config.app.timeout_seconds);
    set_color_enabled(config.app.color);
    init_logger(&config.app.log_level);
    info("Iniciando ani-es-rs");

    migrate_legacy_db_if_exists()?;
    let mut history = load_history()?;
    let mut cache = ScraperCache::new();

    let client = JkanimeProvider::build_client_with_timeout(config.app.timeout_seconds)?;

    match args.command {
        Some(Commands::Watchlist { action }) => {
            let mut watchlist = load_watchlist()?;
            match action {
                WatchlistAction::Add { title } => {
                    let results = search_anime_cached_with_provider(
                        &client,
                        provider.as_ref(),
                        &title,
                        &mut cache,
                    )?;
                    let selected = results
                        .iter()
                        .find(|result| result.title.eq_ignore_ascii_case(title.trim()))
                        .or_else(|| results.first())
                        .ok_or_else(|| {
                            anyhow::anyhow!("No se encontraron resultados para '{title}'")
                        })?;
                    add_watchlist_for_provider(
                        &mut watchlist,
                        selected.title.clone(),
                        selected.slug.clone(),
                        provider.name(),
                    )?;
                    println!(
                        "{}",
                        color(format!("'{}' añadido a watchlist.", selected.title), GREEN)
                    );
                }
                WatchlistAction::Remove { title } => {
                    ensure_entry_provider(&watchlist, &title, provider.name())?;
                    remove_watchlist(&mut watchlist, &title)?;
                    println!(
                        "{}",
                        color(format!("'{}' eliminado de watchlist.", title), GREEN)
                    );
                }
                WatchlistAction::List => {
                    if watchlist.is_empty() {
                        println!("{}", color("Watchlist vacia.", YELLOW));
                    } else {
                        let mut entries: Vec<_> = watchlist.iter().collect();
                        entries.sort_by(|a, b| a.1.added_at.cmp(&b.1.added_at));
                        for (title, entry) in entries {
                            let last_cap = if ensure_provider_matches(
                                entry.provider.as_deref(),
                                provider.as_ref(),
                                "watchlist",
                                title,
                            )
                            .is_ok()
                            {
                                history
                                    .get(title)
                                    .filter(|history_entry| {
                                        ensure_provider_matches(
                                            history_entry.provider.as_deref(),
                                            provider.as_ref(),
                                            "historial",
                                            title,
                                        )
                                        .is_ok()
                                    })
                                    .map(|history_entry| history_entry.last_cap)
                                    .unwrap_or(0)
                            } else {
                                0
                            };
                            println!(
                                "{}",
                                watchlist_row(
                                    &color(title, CYAN),
                                    &color(watchlist_status_label(entry.status.clone()), GREEN),
                                    &entry.added_at,
                                    last_cap
                                )
                            );
                        }
                    }
                }
                WatchlistAction::MarkWatching { title } => {
                    ensure_entry_provider(&watchlist, &title, provider.name())?;
                    mark_status(&mut watchlist, &title, WatchlistStatus::Watching)?;
                    println!(
                        "{}",
                        color(format!("'{}' marcado como viendo.", title), GREEN)
                    );
                }
                WatchlistAction::MarkCompleted { title } => {
                    ensure_entry_provider(&watchlist, &title, provider.name())?;
                    mark_status(&mut watchlist, &title, WatchlistStatus::Completed)?;
                    println!(
                        "{}",
                        color(format!("'{}' marcado como completado.", title), GREEN)
                    );
                }
                WatchlistAction::MarkPlanned { title } => {
                    ensure_entry_provider(&watchlist, &title, provider.name())?;
                    mark_status(&mut watchlist, &title, WatchlistStatus::Planned)?;
                    println!(
                        "{}",
                        color(format!("'{}' marcado como planeado.", title), GREEN)
                    );
                }
            }
            return Ok(());
        }
        Some(Commands::History { clear }) => {
            run_history_command(&mut history, clear)?;
            return Ok(());
        }
        Some(Commands::Update { .. }) => {}
        Some(Commands::Doctor) => {
            unreachable!("doctor se ejecuta antes de cargar la configuración")
        }
        None => {}
    }

    if args.r#continue {
        run_continue(
            &client,
            &mut history,
            &mut cache,
            provider.as_ref(),
            args.no_fzf,
            args.auto_next,
        )?;
        return Ok(());
    }

    if args.query.is_some() || args.episode.is_some() || args.no_fzf {
        let query = args.query.unwrap_or_default();
        run_search_and_play(
            &client,
            &mut history,
            &query,
            args.episode,
            args.no_fzf,
            args.auto_next,
            &mut cache,
            provider.as_ref(),
        )?;
        return Ok(());
    }

    run_main_menu(
        &client,
        &mut history,
        &mut cache,
        args.provider,
        config.app.timeout_seconds,
    )
}

fn run_main_menu(
    client: &Client,
    history: &mut HistoryMap,
    cache: &mut ScraperCache,
    initial_provider: ProviderChoice,
    timeout_seconds: u64,
) -> Result<()> {
    let mut provider = create_provider(initial_provider, timeout_seconds);
    let mut provider_choice = initial_provider;
    loop {
        let options = vec![
            color("Buscar anime", BOLD),
            color("Continuar ultimo", BOLD),
            color("Historial", BOLD),
            color("Watchlist", BOLD),
            color("Cambiar proveedor", BOLD),
            color("Salir", BOLD),
        ];

        let action = match select_from_list(
            &options,
            &color(
                format!(
                    "Menu principal — {}: ",
                    provider_display_name(provider_choice)
                ),
                CYAN,
            ),
            "~8",
        ) {
            Ok(Some(a)) => a,
            Ok(None) => {
                println!("{}", color("Hasta luego", GREEN));
                return Ok(());
            }
            Err(_) => {
                eprintln!(
                    "{}",
                    color(
                        "Error: fzf no esta instalado. Instalalo para usar el menu interactivo.",
                        RED
                    )
                );
                std::process::exit(1);
            }
        };

        match action.as_str() {
            "Cambiar proveedor" => {
                let choices = vec![
                    "JKAnime".to_string(),
                    "AnimeAV1".to_string(),
                    "Volver".to_string(),
                ];
                let selected = match select_from_list(&choices, "Proveedor:", "~6") {
                    Ok(Some(choice)) => choice,
                    Ok(None) | Err(_) => continue,
                };
                if let Some(choice) = provider_choice_from_menu(&selected) {
                    provider_choice = choice;
                    provider = create_provider(choice, timeout_seconds);
                    println!(
                        "{}",
                        color(
                            format!("Proveedor activo: {}", provider_display_name(choice)),
                            GREEN
                        )
                    );
                }
            }
            "Buscar anime" => {
                let query = match prompt_search("") {
                    Ok(q) => q,
                    Err(_) => continue,
                };
                if query.is_empty() {
                    continue;
                }
                if let Err(error) = run_search_and_play(
                    client,
                    history,
                    &query,
                    None,
                    false,
                    false,
                    cache,
                    provider.as_ref(),
                ) {
                    eprintln!("{}", color(format!("Error: {error:#}"), RED));
                }
            }
            "Continuar ultimo" => {
                if let Err(error) =
                    run_continue(client, history, cache, provider.as_ref(), false, false)
                {
                    eprintln!("{}", color(format!("Error: {error:#}"), RED));
                }
            }
            "Historial" => {
                show_history(client, history, cache, provider.as_ref())?;
            }
            "Watchlist" => {
                show_watchlist_menu(client, history, cache, provider.as_ref())?;
            }
            "Salir" => {
                println!("{}", color("Hasta luego", GREEN));
                return Ok(());
            }
            _ => break,
        }
    }

    Ok(())
}

fn run_history_command(history: &mut HistoryMap, clear: bool) -> Result<()> {
    if clear {
        print!("¿Borrar todo el historial? [s/N] ");
        std::io::stdout().flush()?;
        let mut answer = String::new();
        std::io::stdin().read_line(&mut answer)?;
        if matches!(
            answer.trim().to_ascii_lowercase().as_str(),
            "s" | "si" | "sí" | "y" | "yes"
        ) {
            *history = HistoryMap::default();
            save_history(history)?;
            println!("{}", color("Historial borrado.", GREEN));
        } else {
            println!("Operación cancelada.");
        }
        return Ok(());
    }

    if history.is_empty() {
        println!("{}", color("Sin historial", YELLOW));
        return Ok(());
    }

    for (title, entry) in ani_es_rs::history::sorted_by_recent(history) {
        println!("{}", history_row(&title, &entry));
    }
    Ok(())
}

fn watchlist_status_label(status: WatchlistStatus) -> &'static str {
    match status {
        WatchlistStatus::Planned => "Planeado",
        WatchlistStatus::Watching => "Viendo",
        WatchlistStatus::Completed => "Completado",
    }
}

fn watchlist_row(title: &str, status: &str, added_at: &str, last_cap: u32) -> String {
    let progress = if last_cap > 0 {
        format!(" — episodio {last_cap}")
    } else {
        String::new()
    };
    format!("- {title} [{status}] (añadido: {added_at}){progress}")
}

fn parse_selected_title_slug(selection: &str) -> Option<(String, String)> {
    let inner = selection.strip_suffix(')')?;
    let (title, slug) = inner.rsplit_once(" (")?;
    Some((title.to_string(), slug.to_string()))
}

fn find_selected_result<'a>(
    results: &'a [AnimeSearchResult],
    selection: &str,
) -> Option<&'a AnimeSearchResult> {
    let (_, slug) = parse_selected_title_slug(selection)?;
    results.iter().find(|result| result.slug == slug)
}

fn noninteractive_continue_result<'a>(
    results: &'a [AnimeSearchResult],
    history_title: &str,
) -> Option<&'a AnimeSearchResult> {
    results
        .iter()
        .find(|result| result.title == history_title)
        .or_else(|| results.first())
}

fn ensure_provider_matches(
    saved_provider: Option<&str>,
    active_provider: &dyn AnimeProvider,
    entry_kind: &str,
    title: &str,
) -> Result<()> {
    let saved_provider = saved_provider.unwrap_or("jkanime");
    if saved_provider != active_provider.name() {
        anyhow::bail!(
            "{entry_kind} '{title}' está guardado con el proveedor '{saved_provider}'. Repite el comando con `--provider {saved_provider}`."
        );
    }
    Ok(())
}

fn history_row(title: &str, entry: &ani_es_rs::models::HistoryEntry) -> String {
    let progress = if entry.progress.is_empty() {
        "00:00:00"
    } else {
        &entry.progress
    };
    format!("{title} — episodio {} — {progress}", entry.last_cap.max(1))
}

fn show_history(
    client: &Client,
    history: &mut HistoryMap,
    cache: &mut ScraperCache,
    provider: &dyn AnimeProvider,
) -> Result<()> {
    loop {
        if history.is_empty() {
            println!("{}", color("Sin historial", YELLOW));
            return Ok(());
        }

        let entries = ani_es_rs::history::sorted_by_recent(history);
        let titles: Vec<String> = entries.iter().map(|(title, _)| title.clone()).collect();
        let rows: Vec<String> = entries
            .iter()
            .map(|(title, entry)| history_row(title, entry))
            .collect();

        let selected = match select_from_list(&rows, "Historial (esc para volver): ", "~20")? {
            Some(selected) => selected,
            None => return Ok(()),
        };
        let Some(index) = rows.iter().position(|row| row == &selected) else {
            continue;
        };
        let title = titles[index].clone();

        let action = match select_from_list(
            &["Continuar".into(), "Borrar".into(), "Volver".into()],
            &format!("{}: ", title),
            "~6",
        )? {
            Some(action) => action,
            None => continue,
        };

        match action.as_str() {
            "Continuar" => {
                let Some(entry) = history.get(&title).cloned() else {
                    continue;
                };
                if let Err(error) = ensure_provider_matches(
                    entry.provider.as_deref(),
                    provider,
                    "historial",
                    &title,
                ) {
                    eprintln!("{}", color(format!("{error}"), YELLOW));
                    continue;
                }
                let slug = if let Some(slug) = entry.slug.as_ref() {
                    slug.clone()
                } else {
                    let results = match search_anime_cached_with_provider(
                        client, provider, &title, cache,
                    ) {
                        Ok(results) => results,
                        Err(error) => {
                            eprintln!(
                                "No se pudo buscar el anime ({error:#}). Continúa manualmente en {}.",
                                history_row(&title, &entry)
                            );
                            continue;
                        }
                    };
                    if results.is_empty() {
                        println!(
                            "No se encontraron resultados; continúa manualmente en {}.",
                            history_row(&title, &entry)
                        );
                        continue;
                    }
                    let result = if results.len() == 1 {
                        results[0].clone()
                    } else {
                        let options: Vec<String> = results
                            .iter()
                            .map(|result| format!("{} ({})", result.title, result.slug))
                            .collect();
                        let Some(choice) =
                            select_from_list(&options, "Selecciona el anime correcto: ", "40%")?
                        else {
                            continue;
                        };
                        let Some((_, slug)) = parse_selected_title_slug(&choice) else {
                            continue;
                        };
                        AnimeSearchResult {
                            title: title.clone(),
                            slug,
                        }
                    };
                    result.slug
                };

                if entry.last_cap == 0 {
                    println!("No hay episodio guardado; comienza desde el episodio 1.");
                }
                if let Err(error) = play_anime(
                    client,
                    history,
                    &title,
                    &slug,
                    entry.last_cap.max(1),
                    &entry.progress,
                    false,
                    false,
                    cache,
                    provider,
                ) {
                    eprintln!(
                        "No se pudo reanudar ({error:#}). Continúa manualmente en {}.",
                        history_row(&title, &entry)
                    );
                }
            }
            "Borrar" => {
                let confirmation = select_from_list(
                    &["Confirmar borrado".into(), "Cancelar".into()],
                    &format!("¿Borrar '{}' del historial? ", title),
                    "~5",
                )?;
                if confirmation.as_deref() == Some("Confirmar borrado")
                    && ani_es_rs::history::delete_history(history, &title)
                {
                    save_history(history)?;
                    println!(
                        "{}",
                        color(format!("'{}' eliminado del historial.", title), GREEN)
                    );
                }
            }
            _ => continue,
        }
    }
}

fn run_continue(
    client: &Client,
    history: &mut HistoryMap,
    cache: &mut ScraperCache,
    provider: &dyn AnimeProvider,
    no_fzf: bool,
    auto_next: bool,
) -> Result<()> {
    let last = ani_es_rs::history::latest_anime_for_provider(history, provider.name());

    if let Some(anime) = last {
        if let Some(entry) = history.get(&anime) {
            ensure_provider_matches(entry.provider.as_deref(), provider, "historial", &anime)?;
        }
        let last_cap = ani_es_rs::history::get_last_cap(history, &anime);
        let progress = ani_es_rs::history::get_progress(history, &anime);
        let mut slug = history.get(&anime).and_then(|e| e.slug.clone());

        if slug.is_none() {
            println!("{}", color("Buscando anime para continuar...", YELLOW));
            let results = match search_anime_cached_with_provider(client, provider, &anime, cache) {
                Ok(results) => results,
                Err(error) => {
                    return Err(error).context("No se pudo buscar el anime para continuar")
                }
            };
            if results.is_empty() {
                println!(
                    "{}",
                    color("No se encontraron resultados para continuar.", RED)
                );
                return Ok(());
            }
            let selected = if results.len() == 1 {
                results.into_iter().next().unwrap()
            } else if no_fzf {
                noninteractive_continue_result(&results, &anime)
                    .cloned()
                    .unwrap()
            } else {
                let options: Vec<String> = results
                    .iter()
                    .map(|r| format!("{} ({})", r.title, r.slug))
                    .collect();
                let selected =
                    select_from_list(&options, "Selecciona el anime para continuar:", "40%");
                if let Ok(Some(sel)) = selected {
                    match parse_selected_title_slug(&sel) {
                        Some((title, slug)) => AnimeSearchResult { title, slug },
                        None => results.into_iter().next().unwrap(),
                    }
                } else {
                    return Ok(());
                }
            };
            slug = Some(selected.slug);
        }

        let slug = slug.as_deref().unwrap_or(&anime);
        play_anime(
            client, history, &anime, slug, last_cap, &progress, auto_next, no_fzf, cache, provider,
        )?;
    } else {
        println!("{}", color("No hay historial de animes recientes.", YELLOW));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn run_search_and_play(
    client: &Client,
    history: &mut HistoryMap,
    query: &str,
    episode: Option<u32>,
    no_fzf: bool,
    auto_next: bool,
    cache: &mut ScraperCache,
    provider: &dyn AnimeProvider,
) -> Result<()> {
    let results = match search_anime_cached_with_provider(client, provider, query, cache) {
        Ok(r) => r,
        Err(e) => {
            return Err(e).context("Error buscando anime");
        }
    };
    if results.is_empty() {
        println!("No se encontraron resultados para: {}", query);
        return Ok(());
    }

    let selected = if no_fzf {
        results.first()
    } else {
        let items: Vec<String> = results
            .iter()
            .map(|result| format!("{} ({})", result.title, result.slug))
            .collect();
        match select_from_list(&items, &color("Selecciona una opción: ", CYAN), "~20") {
            Ok(Some(selection)) => find_selected_result(&results, &selection),
            Ok(None) => return Ok(()),
            Err(_) => {
                eprintln!("{}", color("Error: fzf no esta instalado.", RED));
                return Ok(());
            }
        }
    };
    let Some(selected) = selected else {
        return Ok(());
    };

    let detail = match fetch_anime_detail_with_provider(client, provider, &selected.slug, cache) {
        Ok(d) => d,
        Err(e) => {
            return Err(e).context("Error obteniendo detalle del anime");
        }
    };
    if let Some(entry) = history.get(&detail.title) {
        ensure_provider_matches(
            entry.provider.as_deref(),
            provider,
            "historial",
            &detail.title,
        )?;
    }
    println!("Anime: {}", color(&detail.title, BOLD));
    println!(
        "Episodios: {}",
        color(detail.total_episodes.to_string(), GREEN)
    );

    let progress_entry = history.get(&detail.title);
    let (last_cap, progress) = match progress_entry {
        Some(entry) => (entry.last_cap, entry.progress.clone()),
        None => (0, "00:00:00".to_string()),
    };

    if episode.is_some() || no_fzf {
        let ep = episode.unwrap_or(1);
        if ep == 0 || ep > detail.total_episodes {
            println!("{}", color("Episodio inválido", RED));
            return Ok(());
        }
        play_anime(
            client,
            history,
            &detail.title,
            &detail.slug,
            ep,
            if ep == last_cap {
                &progress
            } else {
                "00:00:00"
            },
            auto_next,
            no_fzf,
            cache,
            provider,
        )?;
    } else if last_cap > 0 && last_cap <= detail.total_episodes {
        play_anime(
            client,
            history,
            &detail.title,
            &detail.slug,
            last_cap,
            &progress,
            auto_next,
            no_fzf,
            cache,
            provider,
        )?;
    } else {
        let cap = match select_episode(detail.total_episodes, &color("Episodio: ", CYAN)) {
            Ok(Some(c)) => c,
            Ok(None) => return Ok(()),
            Err(_) => {
                eprintln!("{}", color("Error: fzf no esta instalado.", RED));
                return Ok(());
            }
        };
        play_anime(
            client,
            history,
            &detail.title,
            &detail.slug,
            cap,
            "00:00:00",
            auto_next,
            no_fzf,
            cache,
            provider,
        )?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn play_anime(
    client: &Client,
    history: &mut HistoryMap,
    title: &str,
    slug: &str,
    mut episode: u32,
    progress: &str,
    auto_next: bool,
    no_fzf: bool,
    cache: &mut ScraperCache,
    provider: &dyn AnimeProvider,
) -> Result<()> {
    let detail = fetch_anime_detail_with_provider(client, provider, slug, cache)?;
    if episode == 0 || episode > detail.total_episodes {
        anyhow::bail!(
            "Episodio {episode} fuera de rango (1-{})",
            detail.total_episodes
        );
    }
    let source = fetch_video_source_with_provider(client, provider, &detail.slug, episode)?;
    let episode_label = format!("{}-{}", title, episode);

    let play_episode = if no_fzf {
        play_video
    } else {
        play_video_with_track_menu
    };
    let pos = play_episode(&source.url, progress, &episode_label)?;
    ani_es_rs::history::update_history_for_provider(
        history,
        title,
        episode,
        &pos,
        Some(detail.slug.clone()),
        provider.name(),
    );
    save_history(history)?;

    if auto_next {
        if episode < detail.total_episodes {
            for next in (episode + 1)..=detail.total_episodes {
                println!("Siguiente: {}-{}", title, next);
                let source =
                    match fetch_video_source_with_provider(client, provider, &detail.slug, next) {
                        Ok(s) => s,
                        Err(e) => {
                            return Err(e).context("Error obteniendo el siguiente episodio");
                        }
                    };
                let pos =
                    match play_episode(&source.url, "00:00:00", &format!("{}-{}", title, next)) {
                        Ok(p) => p,
                        Err(e) => {
                            return Err(e).context("Error reproduciendo el siguiente episodio");
                        }
                    };
                ani_es_rs::history::update_history_for_provider(
                    history,
                    title,
                    next,
                    &pos,
                    Some(detail.slug.clone()),
                    provider.name(),
                );
                save_history(history)?;
            }
        }
        return Ok(());
    }

    if no_fzf {
        return Ok(());
    }

    loop {
        let action = match select_post_episode_action() {
            Ok(Some(a)) => a,
            Ok(None) => break,
            Err(_) => {
                eprintln!("{}", color("Error: fzf no esta instalado.", RED));
                break;
            }
        };

        match action.as_str() {
            "Siguiente" => {
                let Some(next) = next_episode(episode, detail.total_episodes) else {
                    println!("{}", color("No hay más episodios.", YELLOW));
                    break;
                };
                let source =
                    match fetch_video_source_with_provider(client, provider, &detail.slug, next) {
                        Ok(s) => s,
                        Err(e) => {
                            eprintln!("{}", color(format!("Error obteniendo video: {}", e), RED));
                            break;
                        }
                    };
                let pos =
                    match play_episode(&source.url, "00:00:00", &format!("{}-{}", title, next)) {
                        Ok(p) => p,
                        Err(e) => {
                            eprintln!("{}", color(format!("Error reproduciendo: {}", e), RED));
                            break;
                        }
                    };
                episode = next;
                ani_es_rs::history::update_history_for_provider(
                    history,
                    title,
                    episode,
                    &pos,
                    Some(detail.slug.clone()),
                    provider.name(),
                );
                save_history(history)?;
            }
            "Retroceder" => {
                if episode <= 1 {
                    println!("{}", color("No hay episodios anteriores.", YELLOW));
                    continue;
                }
                let prev = episode - 1;
                let source =
                    match fetch_video_source_with_provider(client, provider, &detail.slug, prev) {
                        Ok(s) => s,
                        Err(e) => {
                            eprintln!("{}", color(format!("Error obteniendo video: {}", e), RED));
                            break;
                        }
                    };
                let pos =
                    match play_episode(&source.url, "00:00:00", &format!("{}-{}", title, prev)) {
                        Ok(p) => p,
                        Err(e) => {
                            eprintln!("{}", color(format!("Error reproduciendo: {}", e), RED));
                            break;
                        }
                    };
                episode = prev;
                ani_es_rs::history::update_history_for_provider(
                    history,
                    title,
                    episode,
                    &pos,
                    Some(detail.slug.clone()),
                    provider.name(),
                );
                save_history(history)?;
            }
            "Atras" => {
                break;
            }
            _ => break,
        }
    }
    Ok(())
}

fn next_episode(current: u32, total: u32) -> Option<u32> {
    current.checked_add(1).filter(|next| *next <= total)
}

fn show_watchlist_menu(
    client: &Client,
    history: &mut HistoryMap,
    cache: &mut ScraperCache,
    provider: &dyn AnimeProvider,
) -> Result<()> {
    loop {
        let mut watchlist = load_watchlist()?;
        let options = vec![
            color("Ver watchlist", BOLD),
            color("Añadir anime", BOLD),
            color("Volver", BOLD),
        ];

        let action = match select_from_list(&options, &color("Watchlist:", CYAN), "~8") {
            Ok(Some(a)) => a,
            Ok(None) => break,
            Err(_) => {
                eprintln!("{}", color("Error: fzf no esta instalado.", RED));
                break;
            }
        };

        match action.as_str() {
            "Ver watchlist" => {
                if watchlist.is_empty() {
                    println!("{}", color("Watchlist vacia.", YELLOW));
                    let _ = prompt_search("Presiona enter para volver...");
                    continue;
                }

                let mut entries: Vec<_> = watchlist.iter().collect();
                entries.sort_by_key(|(_, e)| &e.added_at);

                let titles: Vec<String> = entries
                    .iter()
                    .map(|(title, entry)| {
                        let status = watchlist_status_label(entry.status.clone());
                        format!("{} [{}]", title, status)
                    })
                    .collect();

                let selected = match select_from_list(&titles, "Selecciona anime:", "~10") {
                    Ok(Some(s)) => s,
                    Ok(None) => continue,
                    Err(_) => continue,
                };

                let selected_title = if let Some((title, _)) = selected.rsplit_once(" [") {
                    title
                } else {
                    selected.as_str()
                };

                let entry_options = vec![
                    color("Reproducir", BOLD),
                    color("Marcar como viendo", BOLD),
                    color("Marcar como completado", BOLD),
                    color("Marcar como planeado", BOLD),
                    color("Eliminar", BOLD),
                    color("Volver", BOLD),
                ];

                let entry_action =
                    match select_from_list(&entry_options, &color("Accion:", CYAN), "~8") {
                        Ok(Some(a)) => a,
                        Ok(None) => continue,
                        Err(_) => continue,
                    };

                match entry_action.as_str() {
                    "Reproducir" => {
                        let Some(entry) = watchlist.get(selected_title) else {
                            continue;
                        };
                        if let Err(error) = ensure_provider_matches(
                            entry.provider.as_deref(),
                            provider,
                            "watchlist",
                            selected_title,
                        ) {
                            eprintln!("{}", color(format!("{error}"), YELLOW));
                            continue;
                        }
                        let slug = entry.slug.clone();
                        if slug.is_empty() {
                            println!("{}", color("Slug vacio para este anime.", RED));
                            continue;
                        }
                        if let Some(history_entry) = history.get(selected_title) {
                            if let Err(error) = ensure_provider_matches(
                                history_entry.provider.as_deref(),
                                provider,
                                "historial",
                                selected_title,
                            ) {
                                eprintln!("{}", color(format!("{error}"), YELLOW));
                                continue;
                            }
                        }
                        let progress_entry = history.get(selected_title);
                        let (last_cap, progress) = match progress_entry {
                            Some(entry) => (entry.last_cap, entry.progress.clone()),
                            None => (0, "00:00:00".to_string()),
                        };
                        play_anime(
                            client,
                            history,
                            selected_title,
                            &slug,
                            last_cap.max(1),
                            &progress,
                            true,
                            false,
                            cache,
                            provider,
                        )?;
                    }
                    "Marcar como viendo" => {
                        ensure_entry_provider(&watchlist, selected_title, provider.name())?;
                        mark_status(&mut watchlist, selected_title, WatchlistStatus::Watching)?;
                    }
                    "Marcar como completado" => {
                        ensure_entry_provider(&watchlist, selected_title, provider.name())?;
                        mark_status(&mut watchlist, selected_title, WatchlistStatus::Completed)?;
                    }
                    "Marcar como planeado" => {
                        ensure_entry_provider(&watchlist, selected_title, provider.name())?;
                        mark_status(&mut watchlist, selected_title, WatchlistStatus::Planned)?;
                    }
                    "Eliminar" => {
                        ensure_entry_provider(&watchlist, selected_title, provider.name())?;
                        remove_watchlist(&mut watchlist, selected_title)?;
                    }
                    _ => break,
                }
            }
            "Añadir anime" => {
                let title = match prompt_search("Titulo del anime:") {
                    Ok(t) => t,
                    Err(_) => continue,
                };
                if title.is_empty() {
                    continue;
                }
                let results =
                    match search_anime_cached_with_provider(client, provider, &title, cache) {
                        Ok(r) => r,
                        Err(error) => {
                            eprintln!("{}", color(format!("Error buscando anime: {error:#}"), RED));
                            continue;
                        }
                    };
                if results.is_empty() {
                    println!("{}", color("No se encontraron resultados.", YELLOW));
                    continue;
                }

                let selected = if results.len() == 1 {
                    results.into_iter().next().unwrap()
                } else {
                    let options: Vec<String> = results
                        .iter()
                        .map(|r| format!("{} ({})", r.title, r.slug))
                        .collect();
                    let sel = select_from_list(&options, "Selecciona:", "~10");
                    match sel {
                        Ok(Some(s)) => match parse_selected_title_slug(&s) {
                            Some((title, slug)) => AnimeSearchResult { title, slug },
                            None => results.into_iter().next().unwrap(),
                        },
                        _ => continue,
                    }
                };

                let mut wl = load_watchlist()?;
                add_watchlist_for_provider(
                    &mut wl,
                    selected.title.clone(),
                    selected.slug.clone(),
                    provider.name(),
                )?;
                println!(
                    "{}",
                    color(format!("'{}' añadido a watchlist.", selected.title), GREEN)
                );
            }
            _ => break,
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ani_es_rs::models::HistoryEntry;

    #[test]
    fn saved_entries_require_their_original_provider() {
        let animeav1 = AnimeAv1Provider::new();
        let error = ensure_provider_matches(
            Some("animeav1"),
            &JkanimeProvider::new(),
            "historial",
            "One Piece",
        )
        .unwrap_err();
        assert!(error.to_string().contains("--provider animeav1"));
        assert!(
            ensure_provider_matches(None, &JkanimeProvider::new(), "watchlist", "Bleach").is_ok()
        );
        assert!(
            ensure_provider_matches(Some("animeav1"), &animeav1, "watchlist", "One Piece").is_ok()
        );
    }

    #[test]
    fn provider_menu_maps_labels_to_provider_choices() {
        assert!(matches!(
            provider_choice_from_menu("JKAnime"),
            Some(ProviderChoice::Jkanime)
        ));
        assert!(matches!(
            provider_choice_from_menu("AnimeAV1"),
            Some(ProviderChoice::AnimeAv1)
        ));
        assert!(provider_choice_from_menu("Salir").is_none());
    }

    #[test]
    fn provider_flag_is_accepted_after_a_subcommand() {
        let args = Args::try_parse_from([
            "ani-es-rs",
            "watchlist",
            "add",
            "Bleach",
            "--provider",
            "animeav1",
        ])
        .unwrap();
        assert!(matches!(args.provider, ProviderChoice::AnimeAv1));
    }

    #[test]
    fn duplicate_search_titles_resolve_by_selected_slug() {
        let results = vec![
            AnimeSearchResult {
                title: "Series".into(),
                slug: "https://animeav1.com/media/series-1".into(),
            },
            AnimeSearchResult {
                title: "Series".into(),
                slug: "https://animeav1.com/media/series-2".into(),
            },
        ];
        let selected =
            find_selected_result(&results, "Series (https://animeav1.com/media/series-2)").unwrap();
        assert_eq!(selected.slug, "https://animeav1.com/media/series-2");
    }

    #[test]
    fn parses_provider_selection() {
        let args = Args::try_parse_from(["ani-es-rs", "--provider", "animeav1", "bleach"]).unwrap();
        assert!(matches!(args.provider, ProviderChoice::AnimeAv1));
        assert_eq!(args.query.as_deref(), Some("bleach"));
    }

    #[test]
    fn parses_positional_query_and_episode_flags() {
        let args =
            Args::try_parse_from(["ani-es-rs", "bleach", "--episode", "3", "--no-fzf"]).unwrap();
        assert_eq!(args.query.as_deref(), Some("bleach"));
        assert_eq!(args.episode, Some(3));
        assert!(args.no_fzf);
        assert!(!args.auto_next);
        assert!(args.command.is_none());
    }

    #[test]
    fn parses_continue_flag() {
        let args = Args::try_parse_from(["ani-es-rs", "--continue"]).unwrap();
        assert!(args.r#continue);
    }

    #[test]
    fn parses_continue_auto_next_and_no_fzf_flags() {
        let args =
            Args::try_parse_from(["ani-es-rs", "--continue", "--auto-next", "--no-fzf"]).unwrap();
        assert!(args.r#continue);
        assert!(args.auto_next);
        assert!(args.no_fzf);
    }

    #[test]
    fn noninteractive_continue_prefers_an_exact_title_match() {
        let results = vec![
            AnimeSearchResult {
                title: "Bleach: Thousand-Year Blood War".into(),
                slug: "bleach-thousand-year".into(),
            },
            AnimeSearchResult {
                title: "Bleach".into(),
                slug: "bleach".into(),
            },
        ];

        let selected = noninteractive_continue_result(&results, "Bleach").unwrap();

        assert_eq!(selected.slug, "bleach");
    }

    #[test]
    fn noninteractive_continue_falls_back_to_first_search_result() {
        let results = vec![
            AnimeSearchResult {
                title: "Bleach: Thousand-Year Blood War".into(),
                slug: "bleach-thousand-year".into(),
            },
            AnimeSearchResult {
                title: "Bleach".into(),
                slug: "bleach".into(),
            },
        ];

        let selected = noninteractive_continue_result(&results, "Bleach (TV)").unwrap();

        assert_eq!(selected.slug, "bleach-thousand-year");
    }

    #[test]
    fn parses_watchlist_add_subcommand() {
        let args = Args::try_parse_from(["ani-es-rs", "watchlist", "add", "Bleach"]).unwrap();
        match args.command {
            Some(Commands::Watchlist {
                action: WatchlistAction::Add { title },
            }) => assert_eq!(title, "Bleach"),
            other => panic!("unexpected command: {other:?}"),
        }
    }

    #[test]
    fn parses_history_clear_subcommand() {
        let args = Args::try_parse_from(["ani-es-rs", "history", "--clear"]).unwrap();
        match args.command {
            Some(Commands::History { clear }) => assert!(clear),
            other => panic!("unexpected command: {other:?}"),
        }
    }

    #[test]
    fn parses_update_check_flag() {
        let args = Args::try_parse_from(["ani-es-rs", "update", "--check"]).unwrap();
        match args.command {
            Some(Commands::Update { check, yes }) => {
                assert!(check);
                assert!(!yes);
            }
            other => panic!("unexpected command: {other:?}"),
        }
    }

    #[test]
    fn parses_doctor_subcommand() {
        assert!(matches!(
            Args::try_parse_from(["ani-es-rs", "doctor"])
                .unwrap()
                .command,
            Some(Commands::Doctor)
        ));
    }

    #[test]
    fn rejects_unknown_flags() {
        assert!(Args::try_parse_from(["ani-es-rs", "--nope"]).is_err());
    }

    #[test]
    fn history_row_shows_saved_episode_and_position() {
        let entry = HistoryEntry {
            last_cap: 2,
            progress: "00:14:05".to_string(),
            ..HistoryEntry::default()
        };

        assert_eq!(
            history_row("Bleach", &entry),
            "Bleach — episodio 2 — 00:14:05"
        );
    }

    #[test]
    fn watchlist_status_label_maps_each_status() {
        assert_eq!(watchlist_status_label(WatchlistStatus::Planned), "Planeado");
        assert_eq!(watchlist_status_label(WatchlistStatus::Watching), "Viendo");
        assert_eq!(
            watchlist_status_label(WatchlistStatus::Completed),
            "Completado"
        );
    }

    #[test]
    fn watchlist_row_appends_episode_only_when_history_has_progress() {
        let added_at = "2026-01-01T00:00:00Z";
        assert_eq!(
            watchlist_row("Bleach", "Viendo", added_at, 5),
            "- Bleach [Viendo] (añadido: 2026-01-01T00:00:00Z) — episodio 5"
        );
        assert_eq!(
            watchlist_row("Bleach", "Viendo", added_at, 0),
            "- Bleach [Viendo] (añadido: 2026-01-01T00:00:00Z)"
        );
    }

    #[test]
    fn next_episode_respects_limit_and_integer_boundary() {
        assert_eq!(next_episode(2, 3), Some(3));
        assert_eq!(next_episode(3, 3), None);
        assert_eq!(next_episode(u32::MAX, u32::MAX), None);
    }

    #[test]
    fn parses_title_and_slug_from_selection() {
        assert_eq!(
            parse_selected_title_slug("Bleach (https://jkanime.net/bleach/)"),
            Some((
                "Bleach".to_string(),
                "https://jkanime.net/bleach/".to_string()
            ))
        );
        assert_eq!(
            parse_selected_title_slug("Naruto (/naruto/)"),
            Some(("Naruto".to_string(), "/naruto/".to_string()))
        );
    }

    #[test]
    fn returns_none_for_selection_without_slug_suffix() {
        assert_eq!(parse_selected_title_slug("Bleach"), None);
        assert_eq!(parse_selected_title_slug(""), None);
    }
}
