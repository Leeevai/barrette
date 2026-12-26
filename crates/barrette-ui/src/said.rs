//! What other programs say, below the closed shape.

use crate::{
    Action, Id, Look, News, Pointer, State, Ui,
    news::{GAP, ICON, MARGIN, WIDTH, line, share, widths},
    panel::Panel,
    spoken::Kind,
};
use barrette_core::sayings::{self, Saying};
use barrette_draw::{Align, Fonts, Icon, Rect, TextStyle};

/// The most room for a text, unless the open panel is narrower.
const WIDEST: f32 = 420.0;
const SIZE: f32 = 12.5;
/// What is above the bar, which is more for large text, and how high that is.
const ABOVE: f32 = 23.0;
const LARGE: f32 = 5.0;
const BAR: f32 = 4.0;

/// What another program says, as it is shown.
#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    saying: Saying,
    /// How many others have something that goes on.
    others: usize,
    width: f32,
}

impl Said {
    /// Measures what there is to say now. While something goes on, it does not get narrower
    /// than it was `last`.
    pub(crate) fn new(state: &State, look: &Look, fonts: &mut Fonts, last: Option<&Self>) -> Self {
        let (saying, others) = state.said.clone().unwrap_or_default();
        let last = last.filter(|last| saying.goes_on() && last.saying.name == saying.name);
        let mut said = Self {
            width: last.map_or(WIDTH, |last| last.width),
            saying,
            others,
        };
        let mut width = |text: &str, style: TextStyle| match text {
            "" => 0.0,
            // One unit more, so that rounding cuts nothing off.
            text => GAP + fonts.measure(text, &style, 1e4, 2.0).w.ceil() + 1.0,
        };
        let text = width(&said.saying.text, look.bold(SIZE));
        let beside = match said.saying.progress {
            Some(_) => width("100%", numbers(look)) + width(&said.more(), numbers(look)),
            None => ICON + width(&said.more(), look.dim(SIZE)),
        };
        let most = state.settings.panel.width.clamp(WIDTH, WIDEST);
        let needed = 2.0 * MARGIN + text + beside - GAP;
        said.width = needed.max(said.width).min(most);
        said
    }

    /// Whether this is what there is to say now.
    pub(crate) fn is(&self, (saying, others): &(Saying, usize)) -> bool {
        self.saying == *saying && self.others == *others
    }

    pub(crate) fn width(&self) -> f32 {
        self.width
    }

    fn id(&self) -> Id {
        Id::new(("said", &self.saying.name))
    }

    /// What is less important: where a click leads, or how many others there are.
    fn more(&self) -> String {
        match (self.saying.progress, self.others) {
            (None, _) => self.saying.leads_to().unwrap_or_default(),
            (Some(_), 0) => String::new(),
            (Some(_), others) => format!("+{others}"),
        }
    }

    /// How much is done. It only says that everything is once that is true.
    fn percent(&self) -> Option<String> {
        let percent = self.saying.progress?;
        Some(format!("{}%", percent.floor()))
    }
}

/// The style of numbers that change.
fn numbers(look: &Look) -> TextStyle {
    look.dim(SIZE).digits()
}

/// Draws it. A click takes it away, and goes where it leads.
pub(crate) fn draw(ui: &mut Ui, area: Rect, panel: &mut Panel) {
    let Some(News::Said(said)) = &panel.news else {
        return;
    };
    let id = said.id();
    let mut response = ui.interact(id, area);
    response.clicked |= ui.wants_press(id);
    ui.point_with(&response, Pointer::Hand);
    if let Some(percent) = said.saying.progress {
        progress(ui, area, said, percent / 100.0);
    } else {
        let icon = match said.saying.open {
            Some(_) => Icon::ArrowSquareOut,
            None => Icon::ChatCircle,
        };
        let (accent, text, more) = (ui.look.accent, &said.saying.text, said.more());
        // A part of where it leads would say nothing.
        let needed = widths(ui, text, &more);
        let fits = share(area.w - ICON - GAP, needed)[1] == needed[1];
        line(
            ui,
            area,
            (icon, accent),
            text,
            if fits { &more } else { "" },
        );
    }
    if response.clicked {
        let Saying { name, open, .. } = said.saying.clone();
        let goes = open.map(|open| match sayings::site(&open) {
            Some(_) => Action::OpenLink(open),
            None => Action::Open(open),
        });
        panel.actions.extend(goes);
        panel.actions.push(Action::PutAway(name));
    }
}

/// What goes on, and a bar that says how far it is.
fn progress(ui: &mut Ui, area: Rect, said: &Said, share: f32) {
    let area = area.shifted(0.0, 1.0);
    let look = ui.look;
    let style = numbers(look).align(Align::Right);
    let mut width = |text: &str| ui.canvas.measure(text, &style, f32::MAX).w.ceil() + 1.0;
    // The numbers do not move the rest when they get longer.
    let (more, percent) = (said.more(), said.percent().unwrap_or_default());
    let (beside, room) = (width(&more), width("100%"));
    let mut row = Rect { h: ABOVE, ..area };
    ui.text(row.cut_right(room), &percent, &style);
    row.cut_right(GAP);
    if said.others > 0 {
        let place = row.cut_right(beside);
        let words = || format!("{} more", said.others);
        ui.says(place, words, |ui| ui.text(place, &more, &style));
        row.cut_right(GAP);
    }
    ui.text(row, &said.saying.text, &look.bold(SIZE));
    let larger = (style.size / SIZE - 1.0).max(0.0);
    let bar = Rect {
        y: area.y + ABOVE + LARGE * larger,
        h: BAR,
        ..area
    };
    let id = said.id().part("bar");
    let share = ui.ease_along(id, share, share, 0.3, bar, bar.w);
    ui.meter(bar, share, look.accent);
}

/// Lets a screen reader find it, and press it.
pub(crate) fn describe(ui: &mut Ui, area: Rect, panel: &Panel) {
    let Some(News::Said(said)) = &panel.news else {
        return;
    };
    ui.describe(said.id(), Kind::Button, area);
    ui.about(said.id(), |part| {
        part.name.clone_from(&said.saying.text);
        part.more = said.percent().unwrap_or_else(|| said.more());
    });
}
