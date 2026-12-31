//! The app's side of TimelyChurch: what the card asks, a check's findings put into the library
//! and the playlists, the songs shown in services counted for TimelyChurch, and the card kept
//! in step. Runs on the window's thread, from the idle loop; the network is `sync`'s threads'.
//!
//! **Songs** join the library (and its library named TimelyChurch) as ordinary songs with the
//! mark. An update replaces a song nobody has touched, keeping its id, theme and transition; a
//! song the church changed is kept, and the newer version offered (`sp timelychurch newer`).
//!
//! **Playlists** carry a mark too (`service::ServiceOrigin`). A playlist nobody has touched is
//! made again when its service changes; one the church changed is kept and the change offered;
//! one the church deleted is not made again; a service removed in TimelyChurch leaves its
//! playlist, noted as removed. A new song or playlist comes at once; changes wait while
//! anything is on screen, and a song open in the editor waits until it is closed.
//!
//! **Song uses:** a TimelyChurch song counts as shown when it goes on screen from a playlist
//! made from a TimelyChurch service (the playlist in front), on the service's date. Each song
//! counts once per service, whatever happens after (shown again, the app started again), so a
//! rehearsal on the day and the service itself are one use, and showing it on another day is
//! none.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use sp_model::Presentation;

use super::store::SongSeen;
use super::sync::{Said, Status};
use super::view::{Request, RowState, ServiceRow};
use super::wire::{Id, SongUse};
use crate::catalog::{self, Verdict};
use crate::i18n::{tf, tn};
use crate::put_song::{Change, Kind, Who};
use crate::service::{Service, ServiceOrigin};

/// How soon what waits to be applied (something was on screen) is looked at again.
const APPLY_AGAIN: Duration = Duration::from_secs(20);

/// The fingerprint of a playlist as a person sees it: its name and items.
fn playlist_fingerprint(service: &Service) -> String {
    service.fingerprint()
}

fn save_baseline(origin: &mut ServiceOrigin, fingerprint: String) {
    origin.made = fingerprint;
    origin.keeps_repeats = true;
    origin.newer = None;
}

fn now() -> i64 {
    crate::when::unix_now()
}

fn today() -> jiff::civil::Date {
    crate::when::now().date()
}

/// What applying a check did, for the notices.
#[derive(Debug, Default)]
struct Done {
    songs_added: usize,
    updated: usize,
    offered: usize,
    new_playlists: Vec<String>,
    /// The keys of the services they were made from.
    new_services: Vec<String>,
    playlists_offered: Vec<String>,
    removed: Vec<String>,
}

impl crate::App {
    /// Does what the card asked, takes in what the connection's threads found, applies it, and
    /// counts songs shown. Called from the idle loop; says when it next wants to be called.
    pub(crate) fn tick_timelychurch(&mut self) -> Option<Instant> {
        self.timelychurch_requests();
        // The kept token is read again by itself only while nothing is on screen.
        self.timelychurch.on_screen = self.show.anything_live();
        let mut wake = self.timelychurch.tick();
        let said = std::mem::take(&mut self.timelychurch.said);
        if let Some(running) = self.running.as_mut() {
            for said in said {
                match said {
                    Said::Connected(church) => running.home_state.notices.info(tf(
                        "notices.timelychurch.connected",
                        "Connected to TimelyChurch: {church}. Its upcoming services come in as playlists.",
                        &[("church", &church)],
                    )),
                    Said::Disconnected => running.home_state.notices.trouble(super::sync::disconnected_words()),
                    // TimelyChurch's own words (cleaned, and said as its) or ours.
                    Said::Refused(words) => running.home_state.notices.trouble(words),
                    // The system's store for secrets couldn't be read: the connection is kept.
                    Said::NotRead(words) if !self.timelychurch.keychain.denied => {
                        running.home_state.notices.trouble(words)
                    }
                    Said::NotRead(_) => {}
                    Said::NotSaved(words) => running.home_state.notices.trouble(words),
                }
            }
            // Checks that can't reach TimelyChurch: in the card at once, in the notices once an
            // outage, after a while.
            if self.timelychurch.tell_outage(&mut running.home_state.notices) {
                running.home_window.request_redraw();
            }
        }
        if self.timelychurch.check_due() && self.running.is_some() {
            let keys = self.timelychurch_copies().into_iter().map(|(_, key)| key).collect::<HashSet<String>>();
            self.timelychurch.start_check(keys, today(), now());
            wake = soonest(wake, Instant::now() + Duration::from_millis(250));
        }
        // What waits to be applied (something was on screen) is looked at again now and then,
        // not each time the app wakes.
        let due = self.timelychurch.apply_at.is_none_or(|at| at <= Instant::now());
        if self.timelychurch.waiting.is_some() && self.running.is_some() && due {
            self.timelychurch.apply_at =
                if self.timelychurch_apply() { None } else { Some(Instant::now() + APPLY_AGAIN) };
        }
        if let Some(at) = self.timelychurch.apply_at.filter(|_| self.timelychurch.waiting.is_some()) {
            wake = soonest(wake, at);
        }
        self.timelychurch_count_uses();
        self.timelychurch_view();
        wake
    }

    /// What the card asked in the last frame.
    fn timelychurch_requests(&mut self) {
        let Some(request) = self.running.as_mut().and_then(|r| r.home_state.timelychurch.request.take()) else {
            return;
        };
        let outcome = match request {
            Request::Connect { code } => self.timelychurch.pair(&code),
            Request::CheckNow => self.timelychurch.check_now_with_access(crate::secrets::Access::UserRequested),
            Request::Disconnect => {
                self.timelychurch.disconnect();
                crate::applog::event("timelychurch", "the token was forgotten on this computer");
                Ok(())
            }
        };
        if let Some(running) = self.running.as_mut() {
            running.home_state.timelychurch.problem = outcome.err();
            running.home_window.request_redraw();
        }
    }

    /// The places of the TimelyChurch songs in the library, by their marks' keys. Should two
    /// share a key (a song duplicated keeps its mark), the first, the one made, is the one.
    fn timelychurch_places(&self) -> HashMap<String, usize> {
        let mut places = HashMap::new();
        for (at, key) in self.timelychurch_copies() {
            places.entry(key).or_insert(at);
        }
        places
    }

    /// The TimelyChurch songs in the library: their places and their marks' keys.
    pub(crate) fn timelychurch_copies(&self) -> Vec<(usize, String)> {
        let removed = self.running.as_ref().map(|r| r.home_state.removed_songs.clone()).unwrap_or_default();
        self.show
            .presentations()
            .iter()
            .enumerate()
            .filter(|(at, _)| !self.app_made(*at) && !removed.contains(at))
            .filter_map(|(at, song)| {
                let mark = song.catalog.as_ref().filter(|mark| mark.source == super::SOURCE)?;
                Some((at, mark.key.clone()))
            })
            .collect()
    }

    /// Puts what the last check found into the library and the playlists. Changes wait while
    /// anything is on screen: true once all of it is in.
    fn timelychurch_apply(&mut self) -> bool {
        let Some(fetched) = self.timelychurch.waiting.clone() else { return true };
        let full = !self.show.anything_live();
        let church = self.timelychurch.church();
        let when = now();
        // Cleared only where something has to wait.
        let mut complete = true;
        let mut done = Done::default();
        let mut copies = self.timelychurch_places();
        // Whether this pass changed anything: only then is it saved, said and drawn.
        let mut changed = false;
        for ((song, arrangement), sent) in &fetched.songs {
            let made = super::make_song(&church, sent, sp_model::MOST_LINES, when);
            let key = made.song.catalog.as_ref().map(|mark| mark.key.clone()).unwrap_or_default();
            match copies.get(&key).copied() {
                None => {
                    let said = joined_words(&made);
                    let (at, _) = self.timelychurch_file(made.song);
                    copies.insert(key.clone(), at);
                    done.songs_added += 1;
                    changed = true;
                    crate::applog::event("timelychurch", &said);
                }
                Some(at) => {
                    if !full || self.running.as_ref().is_some_and(|r| r.home_state.update_waits(at)) {
                        complete = false;
                        continue;
                    }
                    let Some(old) = self.show.presentations().get(at).map(|song| (**song).clone()) else { continue };
                    let verdict = catalog::judge(&old, &super::fresh_source(&made));
                    let song = match &verdict {
                        Verdict::Update => Some(catalog::refreshed_song(&old, made.song)),
                        other => catalog::marked(&old, other),
                    };
                    if let Some(song) = song {
                        if !self.replace_song_quietly(at, song) {
                            complete = false;
                            continue;
                        }
                        self.timelychurch.hold_song(key.clone());
                        changed = true;
                    }
                    match verdict {
                        Verdict::Update => done.updated += 1,
                        Verdict::Offer(_) => done.offered += 1,
                        _ => {}
                    }
                }
            }
            // When the list of the check that fetched it said the song last changed, as it said it
            // (the next lists are compared with that); the song's own time when it doesn't say.
            let listed = fetched.stamp(song, arrangement.as_ref());
            self.timelychurch.settings.saw_song(SongSeen {
                song: song.clone(),
                arrangement: arrangement.clone(),
                key,
                updated_at: listed.or_else(|| sent.updated_at.clone()),
                fetched_at: when,
                gone: false,
            });
        }
        for (song, arrangement) in &fetched.gone {
            let key = self
                .timelychurch
                .settings
                .seen_song(song, arrangement.as_ref())
                .map_or_else(|| super::song_key(&church, song, arrangement.as_ref()), |seen| seen.key.clone());
            if let Some(at) = copies.get(&key).copied() {
                if !full || self.running.as_ref().is_some_and(|r| r.home_state.update_waits(at)) {
                    complete = false;
                    continue;
                }
                let marked = self.show.presentations().get(at).and_then(|old| catalog::marked(old, &Verdict::Gone));
                if let Some(song) = marked.filter(|_| {
                    self.show.presentations().get(at).is_some_and(|old| old.catalog.as_ref().is_some_and(|m| !m.gone))
                }) {
                    if !self.replace_song_quietly(at, song) {
                        complete = false;
                        continue;
                    }
                    self.timelychurch.hold_song(key.clone());
                    changed = true;
                }
            }
            self.timelychurch.settings.saw_song(SongSeen {
                song: song.clone(),
                arrangement: arrangement.clone(),
                key,
                updated_at: fetched.stamp(song, arrangement.as_ref()),
                fetched_at: when,
                gone: true,
            });
        }
        // The library keys of the songs made, by what each service asks for.
        let library_keys: HashMap<(Id, Option<Id>), (String, usize)> = {
            let song_keys = self.running.as_ref().map(|r| r.home_state.song_keys.clone()).unwrap_or_default();
            self.timelychurch
                .settings
                .songs
                .iter()
                .filter(|seen| !seen.gone)
                .filter_map(|seen| {
                    let at = copies.get(&seen.key)?;
                    Some(((seen.song.clone(), seen.arrangement.clone()), (song_keys.get(*at)?.clone(), *at)))
                })
                .collect()
        };
        let follow = super::to_follow(&fetched.list.services);
        let mut planned: Vec<super::PlannedService> =
            follow.iter().map(|(service, setlist)| super::from_service(service, *setlist)).collect();
        super::distinct_names(&mut planned);
        let keys: Vec<String> =
            follow.iter().map(|(service, _)| super::service_key(&church, &super::Made::of(service))).collect();
        let seen_before: Vec<String> = self.timelychurch.settings.services.iter().map(|s| s.key.clone()).collect();
        // What must not move under the operator: a playlist holding the song on screen, whichever
        // it is. (A chosen item with nothing on screen holds nothing: it is chosen again in the
        // playlist made again.)
        let live_song = self.show.live().and_then(|live| {
            self.running.as_ref().and_then(|r| r.home_state.song_keys.get(live.presentation).cloned())
        });
        // The playlists waiting for their song to leave the screen, for the card.
        let mut held = Vec::new();
        self.refresh_playlist_song_titles();
        let titles: HashMap<&str, &str> = library_keys
            .values()
            .filter_map(|(key, at)| Some((key.as_str(), self.show.presentations().get(*at)?.title.as_str())))
            .collect();
        let Some(running) = self.running.as_mut() else { return false };
        let services = &mut running.home_state.services;
        for (planned, key) in planned.iter().zip(&keys) {
            let mut made = super::to_service(planned, |song, arrangement| {
                library_keys.get(&(song.clone(), arrangement.cloned())).map(|(key, _)| key.clone())
            });
            made.refresh_song_titles(|key| titles.get(key).copied());
            let made_fingerprint = playlist_fingerprint(&made);
            let place = services.list.iter().position(|playlist| {
                playlist.origin.as_ref().is_some_and(|origin| origin.source == super::SOURCE && origin.key == *key)
            });
            match place {
                Some(at) => {
                    let front = at == services.front_at();
                    let step = playlist_step(&services.list[at], &made);
                    let waits = must_wait(&services.list[at], live_song.as_deref());
                    // The item chosen in the playlist in front (a song, a heading or a place kept),
                    // and where: chosen again after, where it is then.
                    let chosen = services
                        .chosen
                        .filter(|_| front)
                        .and_then(|item| Some((item, services.list[at].items.get(item)?.clone())));
                    let playlist = &mut services.list[at];
                    let Some(origin) = playlist.origin.as_mut() else { continue };
                    let mut playlist_changed = false;
                    if origin.removed {
                        origin.removed = false;
                        playlist_changed = true;
                    }
                    if origin.date != planned.date {
                        origin.date.clone_from(&planned.date);
                        playlist_changed = true;
                    }
                    match step {
                        PlaylistStep::Nothing => {}
                        // Never under the operator (`must_wait`): it waits, the card says so, and
                        // it is looked at again (checks go on meanwhile, the newest kept).
                        PlaylistStep::Remake if waits => {
                            complete = false;
                            held.push(playlist.name.clone());
                        }
                        PlaylistStep::Remake => {
                            save_baseline(origin, made_fingerprint);
                            playlist.name = made.name;
                            playlist.items = made.items;
                            playlist_changed = true;
                            if front {
                                let again =
                                    chosen.as_ref().and_then(|(was, item)| found_again(&playlist.items, item, *was));
                                services.chosen = again;
                                // The item open is one made again, not one opened since.
                                running.home_state.open_as_chosen = None;
                            }
                        }
                        PlaylistStep::Offer(newer) => {
                            origin.newer = Some(newer);
                            done.playlists_offered.push(playlist.name.clone());
                            playlist_changed = true;
                        }
                        PlaylistStep::UpdateBaseline => {
                            save_baseline(origin, made_fingerprint);
                            playlist_changed = true;
                        }
                        PlaylistStep::Withdraw => {
                            origin.newer = None;
                            playlist_changed = true;
                        }
                    }
                    services.changed |= playlist_changed;
                    changed |= playlist_changed;
                }
                None if self.timelychurch.settings.let_go.contains(key) => {}
                // Followed before and gone from the playlists: the church deleted it.
                None if seen_before.contains(key) => {
                    self.timelychurch.settings.let_go.push(key.clone());
                    changed = true;
                }
                None => {
                    // Followed from now on, also while the rest of the check waits: deleted
                    // meanwhile, it isn't made again. When it last changed is noted once all of
                    // it is in.
                    let date = planned.date.clone();
                    let seen = super::store::ServiceSeen { key: key.clone(), updated_at: None, date };
                    self.timelychurch.settings.services.push(seen);
                    done.new_playlists.push(made.name.clone());
                    done.new_services.push(key.clone());
                    services.list.push(Service {
                        origin: Some(ServiceOrigin {
                            source: super::SOURCE.to_owned(),
                            key: key.clone(),
                            made: made_fingerprint,
                            keeps_repeats: true,
                            date: planned.date.clone(),
                            newer: None,
                            removed: false,
                        }),
                        ..made
                    });
                    services.changed = true;
                    changed = true;
                }
            }
        }
        self.timelychurch.held = held;
        if complete {
            // A service no longer in a list answered now, while its date is still inside the
            // dates asked for, was removed in TimelyChurch. One whose date has passed has only
            // dropped out of the dates asked for. A list with a service that couldn't be read, or
            // one that goes on on another page, says nothing of what is missing from it.
            if fetched.fresh && fetched.list.whole() {
                for key in removed_services(&self.timelychurch.settings.services, &keys, &fetched.from) {
                    let playlist = services.list.iter_mut().find(|playlist| {
                        playlist.origin.as_ref().is_some_and(|o| o.source == super::SOURCE && o.key == key)
                    });
                    if let Some(playlist) = playlist
                        && let Some(origin) = playlist.origin.as_mut().filter(|origin| !origin.removed)
                    {
                        origin.removed = true;
                        services.changed = true;
                        done.removed.push(playlist.name.clone());
                    }
                }
            }
            // A service with a song that couldn't be fetched isn't taken as seen as it is now,
            // so the next check asks for its songs again.
            let failed = |service: &super::Service| {
                service.items.iter().any(|item| {
                    let asked = (item.song_id.clone().unwrap_or_default(), item.arrangement_id.clone());
                    item.song_id.is_some() && fetched.failed.contains(&asked)
                })
            };
            self.timelychurch.settings.services = follow
                .iter()
                .zip(&keys)
                .map(|((service, setlist), key)| super::store::ServiceSeen {
                    key: key.clone(),
                    updated_at: if failed(service) || setlist.is_some_and(failed) {
                        None
                    } else {
                        service.updated_at.clone()
                    },
                    date: service.date.clone(),
                })
                .collect();
            self.timelychurch.settings.let_go.retain(|key| keys.contains(key));
            self.write_new_playlists(&done);
            self.timelychurch.applied(&fetched);
        } else if changed {
            self.write_new_playlists(&done);
            self.timelychurch.save_settings();
        }
        self.timelychurch_say(&done);
        if (changed || complete)
            && let Some(running) = self.running.as_mut()
        {
            running.home_window.request_redraw();
        }
        complete
    }

    /// A new playlist is in the playlists' file before the settings say its service is followed: if
    /// the app ended between the two, the next start would take it for one the church deleted.
    /// When the playlists can't be written, the settings leave the service out until they are.
    fn write_new_playlists(&mut self, done: &Done) {
        if !done.new_playlists.is_empty() {
            self.timelychurch.hold_new_services(done.new_services.iter().cloned());
            self.write_playlists();
        }
    }

    /// These files were written: the songs changed by TimelyChurch among them are noted as fetched
    /// ([`Connection::hold_song`]), but for one changed since, whose own save is still to come.
    pub(crate) fn timelychurch_files_written(&mut self, files: &[std::path::PathBuf]) {
        if files.is_empty() || !self.timelychurch.holds_songs() {
            return;
        }
        let written = |at: usize| {
            self.sources.get(at).and_then(Option::as_deref).map(crate::load::song_file_for).is_some_and(|file| {
                files.contains(&file) && !self.stamps.is_writing(&file) && !self.unsaved.contains(&at)
            })
        };
        let places = self.timelychurch_places();
        let keys: Vec<String> = places.into_iter().filter(|(_, at)| written(*at)).map(|(key, _)| key).collect();
        self.timelychurch.songs_written(keys);
    }

    /// Files a song made from TimelyChurch in the library, and in the library named
    /// TimelyChurch (made the first time). Its place and library key.
    fn timelychurch_file(&mut self, song: Presentation) -> (usize, String) {
        let (at, key) = self.store_song(song);
        if let Some(running) = self.running.as_mut() {
            let state = &mut running.home_state;
            let library = match state.libraries.iter().position(|library| library.name == super::SOURCE_NAME) {
                Some(library) => library,
                None => {
                    state.libraries.push(crate::libraries::Library::new(super::SOURCE_NAME.to_owned()));
                    state.libraries.len() - 1
                }
            };
            if !state.libraries[library].has(&key) {
                state.libraries[library].songs.push(key.clone());
            }
            state.libraries_changed = true;
        }
        (at, key)
    }

    /// One notice for each kind of thing a check changed.
    fn timelychurch_say(&mut self, done: &Done) {
        let Some(running) = self.running.as_mut() else { return };
        let notices = &mut running.home_state.notices;
        let count = |n: usize| n as u64;
        if !done.new_playlists.is_empty() {
            let names = done.new_playlists.join(", ");
            notices.info(tn(
                "notices.timelychurch.new_playlists",
                count(done.new_playlists.len()),
                "{n} playlist came from TimelyChurch: {names}.",
                "{n} playlists came from TimelyChurch: {names}.",
                &[("names", &names)],
            ));
        }
        if done.updated > 0 {
            notices.info(tn(
                "notices.timelychurch.updated",
                count(done.updated),
                "{n} song from TimelyChurch brought up to date.",
                "{n} songs from TimelyChurch brought up to date.",
                &[],
            ));
        }
        if done.offered > 0 {
            notices.info(tn(
                "notices.timelychurch.offered",
                count(done.offered),
                "{n} song you changed has a newer version in TimelyChurch; yours is kept.",
                "{n} songs you changed have a newer version in TimelyChurch; yours are kept.",
                &[],
            ));
        }
        for name in &done.playlists_offered {
            notices.info(tf(
                "notices.timelychurch.playlist_offered",
                "{name} changed in TimelyChurch; your playlist, which you changed, is kept.",
                &[("name", name)],
            ));
        }
        for name in &done.removed {
            notices.info(tf(
                "notices.timelychurch.removed",
                "{name} was removed in TimelyChurch; its playlist stays.",
                &[("name", name)],
            ));
        }
    }

    /// Counts a TimelyChurch song put on screen from a TimelyChurch service's playlist, on the
    /// service's date, once per song per service (see the module's notes). Refused for now, it
    /// still counts: the uses wait on disk until TimelyChurch answers again.
    fn timelychurch_count_uses(&mut self) {
        if !matches!(self.timelychurch.status, Status::Connected | Status::Refused | Status::Reading) {
            return;
        }
        let Some(live) = self.show.live() else {
            self.timelychurch.looked = None;
            return;
        };
        let Some(here) = self.showing() else { return };
        let Some(running) = self.running.as_ref() else { return };
        let services = &running.home_state.services;
        let look = (live.presentation, here.item, services.front_at());
        if self.timelychurch.looked == Some(look) {
            return;
        }
        self.timelychurch.looked = Some(look);
        let Some(mark) = self.show.presentations().get(live.presentation).and_then(|song| song.catalog.clone()) else {
            return;
        };
        let Some((front, key)) =
            here.item.and_then(|item| running.home_state.song_at_playlist_item(&self.show, live.presentation, item))
        else {
            return;
        };
        let Some(origin) = front.origin.as_ref().filter(|o| o.source == super::SOURCE && !o.removed) else { return };
        let today = today().strftime("%Y-%m-%d").to_string();
        if mark.source != super::SOURCE
            || running.home_state.song_keys.get(live.presentation).map(String::as_str) != Some(key)
            || origin.date.as_deref().is_some_and(|date| date != today)
        {
            return;
        }
        let Some((church, song, arrangement)) = super::parse_song_key(&mark.key) else { return };
        // A song of another church is never told to this one.
        let here = self.timelychurch.church();
        if here.is_empty() || church != here {
            return;
        }
        let Some((kind, service)) = service_of(&origin.key) else { return };
        let key = self.timelychurch.key_sung(&kind, &service, &song);
        let used = SongUse {
            song_id: song.clone(),
            arrangement_id: arrangement,
            used_at: crate::when::rfc3339_seconds(&crate::when::now()),
            service_id: Some(service),
            service_type: Some(kind),
            key,
        };
        let counted_as = format!("{}|{}", origin.key, mark.key);
        if self.timelychurch.count_use(&counted_as, used) {
            // By keys only: the log goes into problem reports, and names never do.
            crate::applog::event(
                "timelychurch",
                &format!("{} was shown in {}: one use to tell TimelyChurch", mark.key, origin.key),
            );
        }
    }

    /// Keeps the card in step with the connection: made again only when something changed.
    fn timelychurch_view(&mut self) {
        let Some(running) = self.running.as_mut() else { return };
        let connection = &self.timelychurch;
        // The playlists of the church paired with (none before one is).
        let church = connection.church();
        let prefix = format!("{church}/");
        let mut rows: Vec<ServiceRow> = running
            .home_state
            .services
            .list
            .iter()
            .filter(|_| !church.is_empty())
            .filter_map(|playlist| {
                let origin = playlist.origin.as_ref().filter(|o| o.source == super::SOURCE)?;
                if !origin.key.starts_with(&prefix) {
                    return None;
                }
                let state = if origin.removed {
                    RowState::Removed
                } else if origin.newer.is_some() {
                    RowState::NewerWaiting
                } else if playlist_fingerprint(playlist) != origin.made {
                    RowState::ChangedHere
                } else {
                    RowState::InStep
                };
                let songs =
                    playlist.items.iter().filter(|item| matches!(item, crate::service::Item::Song { .. })).count();
                Some(ServiceRow { name: playlist.name.clone(), date: origin.date.clone(), songs, state })
            })
            .collect();
        rows.sort_by(|a, b| a.date.cmp(&b.date));
        let view = &mut running.home_state.timelychurch;
        let fresh = super::view::View {
            open: view.open,
            typed_code: view.typed_code.clone(),
            status: connection.status.clone(),
            church: connection.settings.church.clone(),
            address: connection.testing_address().unwrap_or_default().to_owned(),
            last_checked: connection.settings.last_checked,
            checking: connection.checking() || connection.reading(),
            trouble: connection.trouble.clone(),
            unread: connection.unread.clone().filter(|_| connection.status == Status::Reading),
            pair_wait: connection.pair_wait().filter(|_| connection.status == Status::NotConnected),
            problem: view.problem.clone(),
            sent: view.sent.clone(),
            services: rows,
            uses_waiting: connection.uses.queued.len(),
            held: connection.held.clone(),
            request: view.request.clone(),
        };
        // Testing aid: the card in a state, for a picture (`show`). What the person typed and
        // asked stays theirs.
        let fresh = match super::show::staged() {
            Some(staged) => super::view::View {
                open: view.open,
                // A code the state comes with is typed once, as the page first shows.
                typed_code: if super::show::first_time() { staged.typed_code.clone() } else { view.typed_code.clone() },
                problem: staged.problem.clone().or_else(|| view.problem.clone()),
                sent: view.sent.clone(),
                request: view.request.clone(),
                ..staged
            },
            None => fresh,
        };
        if *view != fresh {
            *view = fresh;
            running.home_window.request_redraw();
        }
    }

    /// Takes TimelyChurch's newer version of a song the church changed, as a change the
    /// window makes: it can be undone. Made from the song as TimelyChurch last sent it.
    pub(crate) fn timelychurch_use_newer(&mut self, at: usize) -> Result<String, String> {
        let old = self.show.presentations().get(at).cloned().ok_or("That song is gone.")?;
        let mark = old.catalog.clone().filter(|mark| mark.source == super::SOURCE);
        let Some(mark) = mark else { return Err(format!("{} isn't from TimelyChurch.", old.title)) };
        if mark.newer.is_none() {
            return Err(format!("{} has no newer version waiting.", old.title));
        }
        super::parse_song_key(&mark.key).ok_or("That song's mark can't be read.")?;
        // A song of a church paired before: never made again from another church's song with the
        // same id.
        let church = self.timelychurch.church();
        let Some((song, arrangement)) = super::song_of(&mark.key, &church) else {
            return Err(format!("{} came from another church's TimelyChurch, not the one connected now.", old.title));
        };
        let asked = self
            .timelychurch
            .settings
            .songs
            .iter()
            .find(|seen| seen.key == mark.key)
            .map_or((song.clone(), arrangement.clone()), |seen| (seen.song.clone(), seen.arrangement.clone()));
        let sent = self.timelychurch.kept_song(&church, &asked.0, asked.1.as_ref()).ok_or_else(|| {
            format!("{}: TimelyChurch's version isn't kept on this computer; check again first.", old.title)
        })?;
        let made = super::make_song(&church, &sent, sp_model::MOST_LINES, now());
        let song = catalog::refreshed_song(&old, made.song);
        self.put_song(&Change::new(at, song, Kind::Slides), Who::Command)?;
        crate::applog::event("timelychurch", &format!("{} took the newer version from TimelyChurch", mark.key));
        Ok(format!("{} now has the newer version from TimelyChurch. Undo brings your version back.", old.title))
    }

    /// Puts TimelyChurch's version of a playlist the church changed in its place, one step for Undo.
    /// The error is a sentence.
    pub(crate) fn timelychurch_use_newer_playlist(&mut self, at: usize) -> Result<String, String> {
        let church = self.timelychurch.church();
        let list = self.timelychurch.list.clone();
        let copies = self.timelychurch_places();
        let showing = self.showing();
        let Some(running) = self.running.as_mut() else { return Err("The window isn't open yet.".to_owned()) };
        let song_keys = running.home_state.song_keys.clone();
        let playlist = running.home_state.services.list.get(at).ok_or("That playlist is gone.")?;
        let origin = playlist.origin.clone().filter(|o| o.source == super::SOURCE);
        let Some(mut origin) = origin else { return Err(format!("{} isn't from TimelyChurch.", playlist.name)) };
        if origin.newer.is_none() {
            return Err(format!("{} has no newer version waiting.", playlist.name));
        }
        let follow = super::to_follow(&list.services);
        let mut planned: Vec<super::PlannedService> =
            follow.iter().map(|(service, setlist)| super::from_service(service, *setlist)).collect();
        super::distinct_names(&mut planned);
        let place =
            follow.iter().position(|(service, _)| super::service_key(&church, &super::Made::of(service)) == origin.key);
        let Some(place) = place else { return Err(format!("{} is no longer in TimelyChurch.", playlist.name)) };
        let seen = &self.timelychurch.settings.songs;
        let mut made = super::to_service(&planned[place], |song, arrangement| {
            let seen = seen.iter().find(|s| s.song == *song && s.arrangement.as_ref() == arrangement && !s.gone)?;
            song_keys.get(*copies.get(&seen.key)?).cloned()
        });
        let finder = crate::studio::SongFinder::new(&self.show, &running.home_state);
        made.refresh_song_titles(|key| finder.find(key).map(|at| self.show.presentations()[at].title.as_str()));
        let was = playlist.clone();
        save_baseline(&mut origin, playlist_fingerprint(&made));
        let made = Service { origin: Some(origin), ..made };
        let said = format!("{} is now as TimelyChurch has it. Undo brings your version back.", was.name);
        let step = crate::removed::Removed::PlaylistReplaced { was: Box::new(was), now: Box::new(made.clone()) };
        replace_playlist(&mut running.home_state, at, made, showing.and_then(|showing| showing.item));
        running.home_state.removed.push(step);
        Ok(said)
    }
}

/// What the log says of a song that joined the library: its key (never its title: the log goes
/// into problem reports), the translation under its words and the lines it lacks, and how many
/// names in its order sung name no section.
fn joined_words(made: &super::song::MadeSong) -> String {
    let key = made.song.catalog.as_ref().map(|mark| mark.key.as_str()).unwrap_or("");
    let mut said = format!("a song joined the library ({key})");
    if let Some(second) = &made.second {
        said.push_str(&format!(", with the {second} translation under the words"));
        if made.untranslated > 0 {
            let lines = if made.untranslated == 1 { "line" } else { "lines" };
            said.push_str(&format!(" ({} {lines} untranslated)", made.untranslated));
        }
    }
    if !made.unmatched.is_empty() {
        said.push_str(&format!("; {} name(s) in its order sung with no words", made.unmatched.len()));
    }
    said
}

/// Whether a playlist made from a TimelyChurch service must wait before it is made again, so
/// nothing moves under the operator: while it holds the song on screen (`live_song`, by its
/// library key), in front or not. Only that playlist waits: the others, and the checks, go on.
fn must_wait(playlist: &Service, live_song: Option<&str>) -> bool {
    live_song.is_some_and(|live| playlist.items.iter().any(|item| song_key_of(item) == Some(live)))
}

/// Where an item chosen at `was` is in a playlist made again: the same song (by its key), or the
/// same heading or place kept (by its words), the one nearest where it was when it comes more
/// than once. `None` when it is no longer there.
fn found_again(items: &[crate::service::Item], chosen: &crate::service::Item, was: usize) -> Option<usize> {
    let same = |item: &crate::service::Item| match song_key_of(chosen) {
        Some(key) => song_key_of(item) == Some(key),
        None => item == chosen,
    };
    (0..items.len()).filter(|at| same(&items[*at])).min_by_key(|at| at.abs_diff(was))
}

/// Replaces a playlist. If it is in front, the live song is found again at the closest copy
/// to the old live place and opened there.
pub(crate) fn replace_playlist(state: &mut crate::home::HomeState, at: usize, made: Service, showing: Option<usize>) {
    let services = &mut state.services;
    if at == services.front_at() {
        let again = showing.and_then(|was| {
            let item = services.list[at].items.get(was)?;
            song_key_of(item)?;
            found_again(&made.items, item, was)
        });
        services.chosen = again;
        state.live_item = again;
    }
    services.list[at] = made;
    services.changed = true;
}

/// The library key of the song a playlist item is, if it is one.
fn song_key_of(item: &crate::service::Item) -> Option<&str> {
    match item {
        crate::service::Item::Song { key, .. } => Some(key),
        _ => None,
    }
}

/// What a check does about a playlist made from a TimelyChurch service.
#[derive(Debug, PartialEq, Eq)]
enum PlaylistStep {
    /// As TimelyChurch's service makes it, with nothing offered: nothing to do.
    Nothing,
    /// Nobody has touched it, and the service makes it otherwise now: made again.
    Remake,
    /// The church changed it, and TimelyChurch changed the service too: its version (by this
    /// fingerprint) is offered, never forced, and said once.
    Offer(String),
    /// TimelyChurch's service makes it as it was made again: the offer goes.
    Withdraw,
    /// An older baseline matches the first occurrences, or the whole service (one with no
    /// repeats). Record the full service, with repeats.
    UpdateBaseline,
}

/// What to do about `playlist` (with its mark), now that its service makes `made`.
fn playlist_step(playlist: &Service, made: &Service) -> PlaylistStep {
    let Some(origin) = &playlist.origin else { return PlaylistStep::Nothing };
    let fresh = playlist_fingerprint(made);
    if fresh == origin.made {
        return if origin.newer.is_some() {
            PlaylistStep::Withdraw
        } else if !origin.keeps_repeats {
            // An older baseline equal to the whole service holds every item: marked as full, a
            // reprise added later is offered after a local edit, not taken as the old baseline.
            PlaylistStep::UpdateBaseline
        } else {
            PlaylistStep::Nothing
        };
    }
    if playlist_fingerprint(playlist) == origin.made {
        return PlaylistStep::Remake;
    }
    if !origin.keeps_repeats {
        // Older copies kept only the first occurrence of each song. A full fingerprint can
        // compare repeats, but an older baseline only tells us whether those first occurrences
        // changed. Preserve local edits when the service still matches that baseline.
        let mut seen = HashSet::new();
        let once: Vec<_> =
            made.items.iter().filter(|&item| song_key_of(item).is_none_or(|key| seen.insert(key))).collect();
        if once.len() < made.items.len() && super::fingerprint_of(&(&made.name, once)) == origin.made {
            return PlaylistStep::UpdateBaseline;
        }
    }
    if origin.newer.as_deref() == Some(fresh.as_str()) { PlaylistStep::Nothing } else { PlaylistStep::Offer(fresh) }
}

/// The services a list answered now shows were removed in TimelyChurch: followed before, not in
/// the list, and dated on or after `from`, the first date asked for. One whose date has passed
/// has only dropped out of the dates asked for.
fn removed_services<'a>(seen: &'a [super::store::ServiceSeen], listed: &[String], from: &str) -> Vec<&'a str> {
    seen.iter()
        .filter(|seen| !listed.contains(&seen.key) && seen.date.as_deref().is_none_or(|date| date >= from))
        .map(|seen| seen.key.as_str())
        .collect()
}

/// The kind and id of the service a playlist's key names (`…/setlist/501`).
fn service_of(key: &str) -> Option<(String, Id)> {
    let (rest, id) = key.rsplit_once('/')?;
    let kind = rest.rsplit('/').next()?;
    let id = Id::new(id);
    (matches!(kind, "setlist" | "plan") && id.is_service()).then(|| (kind.to_owned(), id))
}

fn soonest(have: Option<Instant>, at: Instant) -> Option<Instant> {
    Some(have.map_or(at, |have| have.min(at)))
}

impl super::sync::Connection {
    /// The key a song was to be sung in at a service, as the newest services list gave it: the
    /// one of a check still waiting to be applied, where there is one with that service.
    pub fn key_sung(&self, kind: &str, service: &Id, song: &Id) -> Option<String> {
        key_in(self.waiting.iter().map(|waiting| &waiting.list).chain([&self.list]), kind, service, song)
    }
}

/// The key a song is to be sung in at a service, by the first of the lists that has the song in it
/// (one shown from the playlist as it was may be gone from the newest).
fn key_in<'a>(
    lists: impl Iterator<Item = &'a super::wire::ServicesReply>,
    kind: &str,
    service: &Id,
    song: &Id,
) -> Option<String> {
    let item = lists
        .flat_map(|list| &list.services)
        .filter(|s| s.id == *service && s.is_setlist() == (kind == "setlist"))
        .find_map(|found| found.items.iter().find(|item| item.song_id.as_ref() == Some(song)))?;
    item.key.as_deref().map(str::trim).filter(|key| !key.is_empty()).map(str::to_owned)
}

#[cfg(test)]
mod checks {
    use super::*;

    #[test]
    fn a_song_is_sung_in_the_key_the_newest_list_gives() {
        let list_with = |service: &str, song: u32, key: &str| {
            let body = serde_json::json!({"services": [{
                "id": service, "type": "setlist", "name": "Sunday", "date": "2026-12-27",
                "items": [{"id": 1, "type": "song", "title": "Harbour", "song_id": song, "key": key}],
            }]});
            crate::timelychurch::wire::ServicesReply::read(&body.to_string()).expect("a list")
        };
        let list = |service: &str, key: &str| list_with(service, 9, key);
        let (waiting, applied, other) = (list("setlist-5", "A"), list("setlist-5", "G"), list("setlist-6", "C"));
        let key = |lists: &[&crate::timelychurch::wire::ServicesReply]| {
            key_in(lists.iter().copied(), "setlist", &Id::new("setlist-5"), &Id::new("9"))
        };
        assert_eq!(key(&[&waiting, &applied]).as_deref(), Some("A"));
        assert_eq!(key(&[&other, &applied]).as_deref(), Some("G"), "not in the one waiting");
        assert_eq!(key(&[&other]), None);
        let without = list_with("setlist-5", 8, "D");
        assert_eq!(key(&[&without, &applied]).as_deref(), Some("G"), "taken out of the one waiting");
        assert_eq!(key(&[&list("setlist-5", ""), &applied]), None, "its key taken away in the one waiting");
    }

    #[test]
    fn a_playlists_key_names_its_service() {
        assert_eq!(service_of("church-7/setlist/setlist-501"), Some(("setlist".to_owned(), Id::new("setlist-501"))));
        assert_eq!(service_of("127.0.0.1:4320/church-7/plan/plan-9"), Some(("plan".to_owned(), Id::new("plan-9"))));
        assert_eq!(service_of("church-7/song/1"), None);
        assert_eq!(service_of("nothing"), None);
    }

    #[test]
    fn a_playlists_fingerprint_follows_its_name_and_items() {
        let service = |name: &str| Service {
            name: name.to_owned(),
            items: vec![crate::service::Item::song("k", "Song")],
            uids: Default::default(),
            origin: None,
        };
        assert_eq!(playlist_fingerprint(&service("A")), playlist_fingerprint(&service("A")));
        assert_ne!(playlist_fingerprint(&service("A")), playlist_fingerprint(&service("B")));
        let marked = Service {
            origin: Some(ServiceOrigin {
                source: "timelychurch".to_owned(),
                key: "k".to_owned(),
                made: String::new(),
                keeps_repeats: true,
                date: None,
                newer: None,
                removed: true,
            }),
            ..service("A")
        };
        assert_eq!(playlist_fingerprint(&marked), playlist_fingerprint(&service("A")), "the mark isn't the playlist");
    }

    fn playlist(items: &[&str]) -> Service {
        Service {
            name: "Sunday".to_owned(),
            items: items.iter().map(|key| crate::service::Item::song(*key, *key)).collect(),
            uids: Default::default(),
            origin: None,
        }
    }

    #[test]
    fn a_playlist_is_never_made_again_under_the_operator() {
        let sunday = playlist(&["a", "b"]);
        let midweek = playlist(&["c"]);
        // Nothing on screen (an item chosen or not: it isn't an input): made again.
        assert!(!must_wait(&sunday, None));
        // A song on screen holds only a playlist that holds it; the others go on.
        assert!(must_wait(&sunday, Some("b")));
        assert!(!must_wait(&midweek, Some("b")));
        assert!(!must_wait(&sunday, Some("elsewhere")), "something else on screen holds nothing");
        // Off screen: made again.
        assert!(!must_wait(&sunday, None));
        assert_eq!(song_key_of(&sunday.items[1]), Some("b"));
        // A chosen item is found again in the playlist made again: a song by its key, a heading
        // or a place kept by its words, the nearest to where it was.
        use crate::service::Item;
        let heading = |name: &str| Item::Header { name: name.to_owned() };
        let place = |name: &str| Item::Placeholder { name: name.to_owned() };
        let made = vec![heading("Welcome"), Item::song("a", "A"), place("Sermon"), heading("Worship"), place("Sermon")];
        assert_eq!(found_again(&made, &Item::song("a", "A (old title)"), 0), Some(1));
        assert_eq!(found_again(&made, &heading("Worship"), 1), Some(3));
        assert_eq!(found_again(&made, &place("Sermon"), 4), Some(4), "the nearest of two");
        assert_eq!(found_again(&made, &place("Sermon"), 1), Some(2));
        assert_eq!(found_again(&made, &place("Offering"), 2), None, "gone: nothing chosen");
        assert_eq!(song_key_of(&crate::service::Item::Header { name: "Worship".to_owned() }), None);
    }

    /// A playlist as made from `items`, with its mark.
    fn made(items: &[&str]) -> Service {
        let made = playlist(items);
        let origin = ServiceOrigin {
            source: "timelychurch".to_owned(),
            key: "church/setlist/1".to_owned(),
            made: playlist_fingerprint(&made),
            keeps_repeats: true,
            date: None,
            newer: None,
            removed: false,
        };
        Service { origin: Some(origin), ..made }
    }

    #[test]
    fn an_untouched_playlist_is_made_again_and_a_changed_one_only_offered() {
        let ours = made(&["a", "b"]);
        assert_eq!(playlist_step(&ours, &playlist(&["a", "b"])), PlaylistStep::Nothing);
        assert_eq!(playlist_step(&ours, &playlist(&["a", "c"])), PlaylistStep::Remake, "nobody touched it");
        // The church moved a song: TimelyChurch's change is offered, once.
        let changed = Service { items: vec![ours.items[1].clone(), ours.items[0].clone()], ..ours.clone() };
        let newer = playlist(&["a", "c"]);
        let PlaylistStep::Offer(fingerprint) = playlist_step(&changed, &newer) else { panic!("offered") };
        assert_eq!(fingerprint, playlist_fingerprint(&newer));
        let mut offered = changed.clone();
        offered.origin.as_mut().expect("marked").newer = Some(fingerprint);
        assert_eq!(playlist_step(&offered, &newer), PlaylistStep::Nothing, "said once");
        assert_eq!(playlist_step(&offered, &playlist(&["a", "b"])), PlaylistStep::Withdraw, "taken back");
        assert!(matches!(playlist_step(&offered, &playlist(&["d"])), PlaylistStep::Offer(_)), "a newer one again");
        assert_eq!(playlist_step(&playlist(&["a"]), &playlist(&["b"])), PlaylistStep::Nothing, "not TimelyChurch's");
    }

    /// A service that sings a song twice makes a playlist with it twice; checking the same
    /// service again (every check, and after a restart) finds the playlist as it made it, and
    /// adds nothing: the playlist is made again only when the service changed, and then whole.
    #[test]
    fn a_service_with_a_song_twice_checked_again_adds_nothing() {
        let ours = made(&["a", "b", "a"]);
        assert_eq!(ours.items.len(), 3);
        assert_eq!(playlist_step(&ours, &playlist(&["a", "b", "a"])), PlaylistStep::Nothing);
        let saved = crate::service::Services { list: vec![ours.clone()], ..Default::default() };
        let read = crate::service::Services::from_json(&saved.to_json()).expect("read");
        assert_eq!(playlist_step(&read.list[0], &playlist(&["a", "b", "a"])), PlaylistStep::Nothing, "after a restart");
        // The church took the second copy out here: TimelyChurch's playlist is only offered.
        let trimmed = Service { items: ours.items[..2].to_vec(), ..ours.clone() };
        assert!(matches!(playlist_step(&trimmed, &playlist(&["a", "b", "c"])), PlaylistStep::Offer(_)));
        assert_eq!(playlist_step(&trimmed, &playlist(&["a", "b", "a"])), PlaylistStep::Nothing);
        assert!(matches!(playlist_step(&trimmed, &playlist(&["a", "b", "a", "a"])), PlaylistStep::Offer(_)));
    }

    #[test]
    fn a_reprise_is_offered_after_a_local_edit_to_a_service_with_no_repeats() {
        let baseline = made(&["opening", "a", "b"]);
        let edited = Service { items: playlist(&["opening", "b", "a"]).items, ..baseline };
        let saved = crate::service::Services { list: vec![edited], ..Default::default() };
        let read = crate::service::Services::from_json(&saved.to_json()).expect("read");
        let reprise = playlist(&["opening", "a", "b", "a"]);
        assert_eq!(playlist_step(&read.list[0], &reprise), PlaylistStep::Offer(playlist_fingerprint(&reprise)));
    }

    #[test]
    fn an_edited_playlist_saved_before_repeats_were_kept_does_not_get_a_false_offer() {
        let mut old = playlist(&["a", "b"]);
        let origin: ServiceOrigin = serde_json::from_value(serde_json::json!({
            "source": "timelychurch",
            "key": "church/setlist/1",
            "made": playlist_fingerprint(&old),
        }))
        .expect("an origin saved before repeats were kept");
        assert!(!origin.keeps_repeats);
        old.origin = Some(origin);
        let edited = Service { items: playlist(&["b", "a"]).items, ..old.clone() };
        let unchanged = playlist(&["a", "b", "a"]);
        assert_eq!(playlist_step(&old, &unchanged), PlaylistStep::Remake);
        assert_eq!(playlist_step(&edited, &unchanged), PlaylistStep::UpdateBaseline);
        assert!(matches!(playlist_step(&edited, &playlist(&["a", "c", "a"])), PlaylistStep::Offer(_)));
        let mut updated = edited;
        save_baseline(updated.origin.as_mut().unwrap(), playlist_fingerprint(&unchanged));
        let saved = crate::service::Services { list: vec![updated], ..Default::default() };
        let read = crate::service::Services::from_json(&saved.to_json()).expect("read");
        let updated = &read.list[0];
        assert!(updated.origin.as_ref().unwrap().keeps_repeats);
        assert_eq!(playlist_step(updated, &unchanged), PlaylistStep::Nothing);
        assert!(matches!(playlist_step(updated, &playlist(&["a", "b", "a", "a"])), PlaylistStep::Offer(_)));
    }

    #[test]
    fn an_old_baseline_of_a_service_with_no_repeats_is_marked_full_then_offers_a_reprise() {
        let mut old = playlist(&["opening", "a", "b"]);
        let origin: ServiceOrigin = serde_json::from_value(serde_json::json!({
            "source": "timelychurch",
            "key": "church/setlist/1",
            "made": playlist_fingerprint(&old),
        }))
        .expect("an origin saved before repeats were kept");
        old.origin = Some(origin);
        let unchanged = playlist(&["opening", "a", "b"]);
        // The service is as it was: the baseline is marked as full, once, quietly.
        assert_eq!(playlist_step(&old, &unchanged), PlaylistStep::UpdateBaseline);
        save_baseline(old.origin.as_mut().unwrap(), playlist_fingerprint(&unchanged));
        assert_eq!(playlist_step(&old, &unchanged), PlaylistStep::Nothing);
        // Edited here, then a reprise added in TimelyChurch: offered, not taken as the baseline.
        let edited = Service { items: playlist(&["opening", "b", "a"]).items, ..old };
        let reprise = playlist(&["opening", "a", "b", "a"]);
        assert_eq!(playlist_step(&edited, &reprise), PlaylistStep::Offer(playlist_fingerprint(&reprise)));
    }

    #[test]
    fn using_the_newer_playlist_keeps_the_nearest_copy_of_the_live_song_open() {
        let mut state = crate::home::HomeState::default();
        state.services.list[0] = playlist(&["b", "c", "a", "d", "a"]);
        (state.live_item, state.services.chosen) = (Some(4), Some(4));
        replace_playlist(&mut state, 0, playlist(&["b", "a", "c", "a", "d"]), Some(4));
        assert_eq!((state.live_item, state.services.chosen), (Some(3), Some(3)));

        replace_playlist(&mut state, 0, playlist(&["b", "c", "d"]), Some(3));
        assert_eq!((state.live_item, state.services.chosen), (None, None));
    }

    #[test]
    fn a_service_missing_inside_the_dates_was_removed_and_one_past_only_dropped_out() {
        let seen = |key: &str, date: Option<&str>| super::super::store::ServiceSeen {
            key: key.to_owned(),
            updated_at: None,
            date: date.map(str::to_owned),
        };
        let followed = [
            seen("c/setlist/1", Some("2026-12-06")),
            seen("c/plan/2", Some("2026-12-13")),
            seen("c/setlist/3", Some("2026-11-29")),
            seen("c/setlist/4", None),
        ];
        let listed = ["c/setlist/1".to_owned()];
        assert_eq!(removed_services(&followed, &listed, "2026-12-01"), ["c/plan/2", "c/setlist/4"]);
        assert!(removed_services(&followed, &[], "2027-01-01").iter().all(|key| *key == "c/setlist/4"));
    }
}
