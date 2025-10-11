use cf_domains::messages::versions::{Compared, Part, PartKind};

use crate::middlewares::context::Ctx;
use crate::{helpers, paths};

const LINE_BREAK_MARKER: &str = "↵";

pub struct PartView {
    pub kind: PartKind,
    pub text: String,
}

impl PartView {
    pub fn added(&self) -> bool {
        self.kind == PartKind::Added
    }

    pub fn removed(&self) -> bool {
        self.kind == PartKind::Removed
    }
}

fn part_view(part: Part) -> PartView {
    let text = match part.kind {
        PartKind::Same => part.text,
        PartKind::Removed => part.text.replace('\n', LINE_BREAK_MARKER),
        PartKind::Added => part.text.replace('\n', &format!("{LINE_BREAK_MARKER}\n")),
    };

    PartView { kind: part.kind, text }
}

pub struct StandView {
    pub anchor: String,
    pub subject: String,
    pub subject_diff: Vec<PartView>,
    pub content: Vec<PartView>,
    pub unchanged: bool,
    pub verb: &'static str,
    pub author: String,
    pub author_url: Option<String>,
    pub date: String,
    pub datetime: String,
    pub delete_url: Option<String>,
}

pub fn stand_view(ctx: &Ctx, compared: Compared, delete_url: Option<String>) -> StandView {
    let Compared {
        stand,
        subject,
        content,
        unchanged,
    } = compared;

    let anchor = match stand.version_id {
        Some(id) => format!("version-{id}"),
        None => "version-current".to_owned(),
    };

    let verb = if stand.original {
        "verfasst von"
    } else {
        "bearbeitet von"
    };

    StandView {
        anchor,
        subject: stand.subject,
        subject_diff: subject.into_iter().map(part_view).collect(),
        content: content.into_iter().map(part_view).collect(),
        unchanged,
        verb,
        author: stand.author,
        author_url: stand.user_id.map(|id| paths::user_url(ctx, id)),
        date: helpers::posting_date_post(ctx, &stand.written_at),
        datetime: helpers::iso_datetime(&stand.written_at),
        delete_url,
    }
}
