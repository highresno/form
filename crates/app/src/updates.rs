//! New versions of the app: a round button at the far right of the top bar, and what hangs under it. Also what keeps the
//! collection of materials in step.

use crate::app::App;
use crate::home;
use app_engine::Library;
use app_labels::label;
use app_ui_kit::tokens::{self, Type};
use app_ui_kit::{icon, round, segmented, text, toggle, wide_button};
use app_update::{Channel, Fault, Look, Note, Step};
use egui::{Align2, Popup, PopupCloseBehavior, Rect, RectAlign, Sense, Ui, pos2, vec2};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const WIDTH: f32 = 320.0;
const LINE: f32 = 18.0;
/// More changes than this are only counted.
const MOST: usize = 3;
/// Seconds he has to say no before an update that comes by itself.
const WARNING: f64 = 3.0;
const HISTORY: f32 = 220.0;
/// A new version stays when it has lived for so long with his project open.
const WORKS_AFTER: Duration = Duration::from_secs(4);
/// Something that takes longer than this is slow, not broken.
const WORKS_ANYWAY: Duration = Duration::from_secs(25);
/// The collection is looked through again at most this often while it comes in.
const SCAN: Duration = Duration::from_millis(2500);

pub struct UpdateButton {
    open: bool,
    history: bool,
    /// The build he has been told about, so it is said once.
    told: Option<String>,
    welcomed: bool,
    /// The build that comes by itself, and when.
    soon: Option<(String, f64)>,
    /// He said no to this one.
    stopped: Option<String>,
    began: Instant,
    is_up: bool,
    is_closing: bool,
    /// The changes of the collection that have been looked through, and when.
    scanned: (u64, Option<Instant>),
    pub is_scanning: bool,
}

impl Default for UpdateButton {
    fn default() -> Self {
        Self {
            open: false,
            history: false,
            told: None,
            welcomed: false,
            soon: None,
            stopped: None,
            began: Instant::now(),
            is_up: false,
            is_closing: false,
            scanned: (0, None),
            is_scanning: false,
        }
    }
}

/// The hash as people write it.
fn short(commit: &str) -> &str {
    commit.get(..7).unwrap_or(commit)
}

fn name_of(channel: Channel) -> &'static str {
    match channel {
        Channel::Stable => label("channel.stable"),
        Channel::Experimental => label("channel.experimental"),
    }
}

/// The words with something in place of `{}`.
fn filled(code: &str, with: &str) -> String {
    label(code).replacen("{}", with, 1)
}

/// What went wrong with one version does not stop the next one from coming by itself.
fn is_in_the_way(look: &Look) -> bool {
    look.fault.as_ref().is_some_and(|f| !matches!(f, Fault::WentBack(_) | Fault::NotBuilt(_)))
}

/// How far it has come. Nobody knows how many parts a change will touch, so building comes nearer the end all the time.
fn share(step: Step) -> f32 {
    match step {
        Step::Idle | Step::Fetching => 0.0,
        Step::Downloading { done, all } => done as f32 / all.max(1) as f32,
        Step::Building { seconds, .. } => 1.0 - 1.0 / (1.0 + seconds as f32 / 15.0),
        Step::Verifying | Step::Restarting => 1.0,
    }
}

/// Seconds since 1970.
fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn ago(then: u64, now: u64) -> String {
    let minutes = now.saturating_sub(then) / 60;
    match minutes {
        0 => label("time_ago.now").to_owned(),
        1..60 => filled("time_ago.minutes", &minutes.to_string()),
        60..1440 => filled("time_ago.hours", &(minutes / 60).to_string()),
        _ => filled("time_ago.days", &(minutes / 1440).to_string()),
    }
}

pub fn megabytes((done, all): (u64, u64)) -> String {
    let of = |n: u64| (n / 1_000_000).to_string();
    filled("updates.megabytes", &of(done)).replacen("{}", &of(all), 1)
}

impl App {
    // ---- behind the button ----

    /// Called for every picture: is the version sound, is there a change to go over to, has the collection grown.
    pub fn look_after_updates(&mut self, ui: &Ui) {
        self.look_after_collection(ui);
        let ctx = ui.ctx().clone();
        let b = &mut self.update_button;
        if !b.is_up {
            let alive = b.began.elapsed();
            b.is_up = alive >= WORKS_ANYWAY || (alive >= WORKS_AFTER && self.busy.is_none());
            if b.is_up {
                app_update::is_up();
                self.forget_aside();
            } else {
                ctx.request_repaint_after(Duration::from_millis(300));
            }
        }
        if self.update_button.is_closing || self.updates.look().step != Step::Restarting {
            return;
        }
        if self.is_in_the_middle() {
            ctx.request_repaint_after(Duration::from_millis(100));
            return;
        }
        if !self.put_aside() {
            self.updates.stay();
            return;
        }
        self.update_button.is_closing = self.updates.hand_over(&self.his_work());
        if self.update_button.is_closing {
            self.is_leaving = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    /// He holds something, or something is being made that would be lost.
    fn is_in_the_middle(&self) -> bool {
        !self.hold.is_none()
            || self.busy.is_some()
            || self.is_asking()
            || self.chosen.renaming.is_some()
            || self.doc.as_ref().is_some_and(|d| d.store.is_dragging())
    }

    fn look_after_collection(&mut self, ui: &Ui) {
        let changes = self.collection.look().changes;
        let b = &mut self.update_button;
        if changes == b.scanned.0 || b.is_scanning {
            return;
        }
        let wait = b.scanned.1.map_or(Duration::ZERO, |at| SCAN.saturating_sub(at.elapsed()));
        if !wait.is_zero() {
            ui.ctx().request_repaint_after(wait);
            return;
        }
        b.scanned = (changes, Some(Instant::now()));
        self.scan_library();
    }

    /// Looks through the folder away from the window.
    pub fn scan_library(&mut self) {
        let Some(root) = self.library_root.clone() else { return };
        self.update_button.is_scanning = true;
        self.post.away(move |post| post.send(crate::work::News::Library(Box::new(Library::open(&root)))));
    }

    /// What was found takes the place of what was known.
    pub fn take_library(&mut self, new: Library) {
        self.update_button.is_scanning = false;
        self.engine.take_library(new);
        self.shelf.look_again();
        self.layers_again();
        let light = &self.settings.light;
        if self.missing_light && self.engine.library.around.iter().any(|e| e.path == *light) {
            self.set_light();
        }
        self.post.ctx.request_repaint();
    }

    // ---- the button ----

    pub fn update_button(&mut self, ui: &mut Ui) {
        let look = self.updates.look();
        if look.installed.is_none() {
            return;
        }
        self.tell(&look);
        self.by_itself(ui, &look);
        let (part, words) = match look.step {
            Step::Idle if look.next().is_some() => (None, "updates.update_available"),
            Step::Idle => (None, "updates.title"),
            step => (Some(share(step)), "updates.updating"),
        };
        let r = round(ui, "refresh", label(words), self.update_button.open, look.next().is_some(), part);
        if r.clicked() {
            self.update_button.open = !self.update_button.open;
        }
        let mut open = self.update_button.open;
        let frame = egui::Frame::new()
            .fill(tokens::FLOATING)
            .corner_radius(tokens::RADIUS_FLOATING)
            .stroke(egui::Stroke::new(1.0, tokens::EDGE))
            .inner_margin(tokens::SPACE_3);
        let was_just_pressed = r.clicked();
        Popup::from_response(&r)
            .open_bool(&mut open)
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .align(RectAlign::BOTTOM_END)
            .gap(6.0)
            .frame(frame)
            .width(WIDTH)
            .show(|ui| {
                ui.set_width(WIDTH);
                ui.spacing_mut().item_spacing = vec2(0.0, tokens::SPACE_1);
                self.inside_updates(ui, &look);
            });
        // The press that opened it is outside of it.
        if !was_just_pressed && !open {
            self.update_button.open = false;
        }
    }

    fn tell(&mut self, look: &Look) {
        if look.is_first_time && !self.update_button.welcomed {
            self.update_button.welcomed = true;
            let own = look.installed.as_ref().map_or("", |(_, commit)| short(commit));
            self.say("check", filled("message.updated", own));
        }
        let new = look.next().filter(|_| !look.is_switch()).map(|b| b.commit.clone());
        if new.is_some() && new != self.update_button.told {
            self.say("refresh", filled("message.new_change", name_of(look.channel)));
            self.update_button.told = new;
        }
    }

    /// Counts down, unless he is in the middle of something.
    fn by_itself(&mut self, ui: &Ui, look: &Look) {
        let is_free = !self.is_in_the_middle() && look.step == Step::Idle && !is_in_the_way(look);
        let commit = look.next().map(|b| b.commit.clone()).filter(|_| look.may_come_by_itself() && is_free);
        let b = &mut self.update_button;
        let Some(commit) = commit.filter(|c| b.stopped.as_ref() != Some(c)) else {
            b.soon = None;
            return;
        };
        let time = ui.input(|i| i.time);
        ui.ctx().request_repaint_after(Duration::from_millis(200));
        match &b.soon {
            Some((soon, at)) if *soon == commit => {
                if time >= *at {
                    (b.soon, b.open) = (None, false);
                    self.updates.update();
                }
            }
            _ => (b.soon, b.open) = (Some((commit, time + WARNING)), true),
        }
    }

    // ---- what hangs under it ----

    fn inside_updates(&mut self, ui: &mut Ui, look: &Look) {
        let head = row(ui, tokens::CONTROL_SMALL);
        words(ui, head, Align2::LEFT_CENTER, label("updates.title"), Type::Heading, true);
        let checked = match look.checked {
            _ if look.checking && look.checked.is_none() => label("updates.checking").to_owned(),
            Some(at) => filled("updates.checked", &ago(at, now())),
            None => String::new(),
        };
        words(ui, head, Align2::RIGHT_CENTER, &checked, Type::Small, false);
        if look.step == Step::Idle {
            let all = Channel::ALL.map(|c| (c, name_of(c)));
            if let Some(channel) = segmented(ui, &all, look.channel) {
                self.updates.choose(channel);
            }
        }
        if let Some(fault) = &look.fault {
            self.fault(ui, look, fault);
        }
        match (look.step, self.update_button.soon.clone()) {
            (Step::Idle, Some((commit, at))) => {
                let left = (at - ui.input(|i| i.time)).ceil().max(0.0);
                let line = row(ui, tokens::CONTROL_SMALL);
                words(ui, line, Align2::LEFT_CENTER, &filled("updates.soon", &left.to_string()), Type::Strong, true);
                if wide_button(ui, label("updates.stop"), false).clicked() {
                    self.update_button.stopped = Some(commit);
                }
            }
            // What can be done about it stands with what went wrong.
            (Step::Idle, None) if matches!(look.fault, Some(Fault::NotBuilt(_))) => {}
            (Step::Idle, None) => self.idle(ui, look),
            _ => {
                if updating(ui, look) {
                    self.updates.cancel();
                    // Else it would come by itself again at once.
                    self.update_button.stopped = look.taking.as_ref().map(|b| b.commit.clone());
                }
            }
        }
        if let Some(coming) = self.collection.look().coming {
            let line = row(ui, tokens::CONTROL_SMALL);
            words(ui, line, Align2::LEFT_CENTER, label("collection.title"), Type::Label, true);
            words(ui, line, Align2::RIGHT_CENTER, &megabytes(coming), Type::Small, false);
            progress(ui, coming.0 as f32 / coming.1.max(1) as f32);
        }
        if look.step == Step::Idle {
            if look.channel == Channel::Experimental && toggle(ui, label("updates.automatic"), look.automatic) {
                self.updates.set_automatic(!look.automatic);
            }
            self.history(ui, look);
        }
    }

    fn idle(&mut self, ui: &mut Ui, look: &Look) {
        if look.next().is_none() {
            let line = row(ui, tokens::CONTROL_SMALL);
            let none = look.newest.is_none() && look.checked.is_some();
            let said = if none { "updates.no_build" } else { "updates.up_to_date" };
            words(ui, line, Align2::LEFT_CENTER, label(said), Type::Strong, true);
            if let Some(n) = look.newest.as_ref().and_then(|b| b.notes.first()) {
                note(ui, n, "");
            }
            if wide_button(ui, label("updates.check"), false).clicked() {
                self.updates.check();
                self.collection.check();
            }
            return;
        }
        let notes = look.new_notes();
        if !look.is_switch() {
            let said = match notes.len() {
                1 => label("updates.one_new").to_owned(),
                n => filled("updates.many_new", &n.to_string()),
            };
            let line = row(ui, tokens::CONTROL_SMALL);
            words(ui, line, Align2::LEFT_CENTER, &said, Type::Strong, true);
        }
        for n in notes.iter().take(MOST) {
            let crashed = look.bad.contains(&n.commit);
            note(ui, n, if crashed { label("updates.crashed_last_time") } else { "" });
        }
        if notes.len() > MOST {
            let line = row(ui, LINE);
            let more = filled("updates.older", &(notes.len() - MOST).to_string());
            words(ui, line, Align2::LEFT_CENTER, &more, Type::Small, false);
        }
        let go = if look.is_switch() { "updates.switch" } else { "updates.update" };
        if wide_button(ui, label(go), true).clicked() {
            self.updates.update();
        }
        if wide_button(ui, label("updates.not_now"), false).clicked() {
            self.update_button.open = false;
        }
    }

    /// What was put in place before, the newest first.
    fn history(&mut self, ui: &mut Ui, look: &Look) {
        if look.history.is_empty() {
            return;
        }
        let line = row(ui, tokens::CONTROL_SMALL);
        let r = ui.interact(line, ui.scope_id().with("history"), Sense::click());
        words(ui, line, Align2::LEFT_CENTER, label("updates.history"), Type::Label, r.hovered());
        let sign = if self.update_button.history { "down" } else { "right" };
        icon(ui.painter(), sign, line.right_center() - vec2(8.0, 0.0), tokens::ICON_SMALL, tokens::TEXT_MUTED);
        if r.clicked() {
            self.update_button.history = !self.update_button.history;
        }
        if !self.update_button.history {
            return;
        }
        let now = now();
        egui::ScrollArea::vertical().id_salt("history").max_height(HISTORY).show(ui, |ui| {
            for entry in &look.history {
                let about =
                    format!("{} \u{b7} {} \u{b7} {}", ago(entry.at, now), name_of(entry.channel), short(&entry.commit));
                let line = row(ui, LINE);
                words(ui, line, Align2::LEFT_CENTER, &about, Type::Small, false);
                for said in &entry.words {
                    let line = row(ui, LINE);
                    words(ui, line, Align2::LEFT_CENTER, said, Type::Label, true);
                }
            }
        });
    }

    fn fault(&mut self, ui: &mut Ui, look: &Look, fault: &Fault) {
        let (said, about) = match fault {
            Fault::Offline => ("updates.offline", String::new()),
            Fault::Damaged => ("updates.damaged", String::new()),
            Fault::Disk => ("updates.disk", String::new()),
            Fault::NotBuilt(_) => {
                let installed = look.installed.as_ref().map_or("", |(_, commit)| short(commit));
                ("updates.not_built", filled("updates.still_on", installed))
            }
            Fault::WentBack(commit) => ("updates.went_back", filled("updates.went_back_from", short(commit))),
        };
        let line = row(ui, tokens::CONTROL_SMALL);
        words(ui, line, Align2::LEFT_CENTER, label(said), Type::Strong, true);
        ui.painter().rect_filled(Rect::from_min_size(line.min - vec2(8.0, -4.0), vec2(2.0, 16.0)), 0.0, tokens::DANGER);
        if !about.is_empty() {
            let line = row(ui, LINE);
            words(ui, line, Align2::LEFT_CENTER, &about, Type::Small, false);
        }
        if matches!(fault, Fault::NotBuilt(_)) {
            if look.finished.is_some() && wide_button(ui, label("updates.take_finished"), true).clicked() {
                self.updates.take_finished();
            }
            if wide_button(ui, label("updates.try_again"), false).clicked() {
                self.updates.update();
            }
            if wide_button(ui, label("updates.show_log"), false).clicked() {
                self.updates.show_log();
            }
        }
        if wide_button(ui, label("updates.dismiss"), false).clicked() {
            self.updates.dismiss();
        }
    }
}

/// True: he wants it to stop.
fn updating(ui: &mut Ui, look: &Look) -> bool {
    let commit = look.taking.as_ref().map_or("", |b| short(&b.commit));
    let line = row(ui, tokens::CONTROL_SMALL);
    words(ui, line, Align2::LEFT_CENTER, &filled("updates.updating_to", commit), Type::Strong, true);
    let (step, said, about) = match look.step {
        Step::Downloading { done, all } => (1, "updates.downloading", megabytes((done, all))),
        Step::Fetching => (1, "updates.fetching", String::new()),
        Step::Verifying => (2, "updates.verifying", String::new()),
        Step::Building { parts: 0, .. } => (2, "updates.building", String::new()),
        Step::Building { parts: 1, .. } => (2, "updates.building", label("updates.one_part").to_owned()),
        Step::Building { parts, .. } => (2, "updates.building", filled("updates.many_parts", &parts.to_string())),
        Step::Restarting | Step::Idle => (3, "updates.restarting", String::new()),
    };
    progress(ui, share(look.step));
    let line = row(ui, LINE);
    let all = if about.is_empty() { label(said).to_owned() } else { format!("{} \u{b7} {about}", label(said)) };
    words(ui, line, Align2::LEFT_CENTER, &all, Type::Label, true);
    words(ui, line, Align2::RIGHT_CENTER, &filled("updates.step", &step.to_string()), Type::Small, false);
    let can_stop = matches!(look.step, Step::Downloading { .. } | Step::Fetching | Step::Building { .. });
    can_stop && wide_button(ui, label("updates.cancel"), false).clicked()
}

fn row(ui: &mut Ui, high: f32) -> Rect {
    ui.allocate_exact_size(vec2(ui.available_width(), high), Sense::hover()).0
}

fn words(ui: &Ui, place: Rect, align: Align2, said: &str, kind: Type, bright: bool) {
    let color = if bright { tokens::TEXT } else { tokens::TEXT_MUTED };
    text(ui.painter(), align.pos_in_rect(&place), align, said, kind, color, place.width());
}

fn progress(ui: &mut Ui, part: f32) {
    let line = row(ui, 6.0);
    let line = Rect::from_center_size(line.center(), vec2(line.width(), tokens::PROGRESS));
    ui.painter().rect_filled(line, 1.0, tokens::LINE);
    let done = Rect::from_min_size(line.min, vec2(line.width() * part.clamp(0.0, 1.0), line.height()));
    ui.painter().rect_filled(done, 1.0, tokens::ACCENT);
}

fn note(ui: &mut Ui, note: &Note, more: &str) {
    // A change is told in whole, on as many lines as it takes.
    let job = egui::text::LayoutJob::simple(note.words.clone(), Type::Label.font(), tokens::TEXT, ui.available_width());
    let galley = ui.painter().layout_job(job);
    let line = row(ui, galley.size().y);
    ui.painter().galley(pos2(line.min.x, line.min.y), galley, tokens::TEXT);
    let line = row(ui, LINE);
    let more = if more.is_empty() { String::new() } else { format!(" \u{b7} {more}") };
    let about = format!("{} \u{b7} {}{more}", short(&note.commit), ago(note.made, now()));
    words(ui, line, Align2::LEFT_CENTER, &about, Type::Small, false);
}

/// What keeps the app and the collection new, from the start.
pub fn begin(
    post: &crate::work::Post,
    root: Option<&std::path::Path>,
) -> (app_update::Updates, app_collection::Collection) {
    let wake = |ctx: &egui::Context| {
        let ctx = ctx.clone();
        move || ctx.request_repaint()
    };
    let updates = app_update::Updates::start(home::own_build(), wake(&post.ctx));
    // A folder of his own is left as it is.
    let is_own = std::env::var_os("FORM_LIBRARY").is_some();
    let collection = match root.filter(|_| !is_own) {
        Some(root) => app_collection::Collection::start(root.to_owned(), wake(&post.ctx)),
        None => Default::default(),
    };
    (updates, collection)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_is_told_as_people_do() {
        let times = [59, 60, 3599, 7200, 200_000].map(|s| ago(1_000_000 - s, 1_000_000));
        assert_eq!(times, ["just now", "1 min ago", "59 min ago", "2 h ago", "2 d ago"]);
        assert_eq!(ago(10, 5), "just now", "a clock that is wrong does no harm");
        assert_eq!(megabytes((1_500_000, 9_000_000)), "1 of 9 MB");
    }
}
