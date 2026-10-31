use cf_domains::cites::{Cite, CiteVoteType};
use cf_domains::messages::MessageWithThread;
use cf_domains::paths as domain_paths;
use cf_domains::policies::{DeleteCite, EditCite, Policy, VoteCite};
use serde::Serialize;

use crate::helpers;
use crate::middlewares::context::Ctx;
use crate::views::message::{VoteButton, markdown_config};
use crate::views::threads::{format_score, format_score_title};

#[derive(Debug)]
pub struct CiteView {
    pub cite: Cite,
    pub content: String,
    pub origin: Option<Origin>,
    pub voting: Option<CiteVoting>,
    pub edit_url: Option<String>,
    pub delete: Option<DeleteAction>,
}

#[derive(Debug)]
pub struct DeleteAction {
    pub url: String,
    pub return_to: String,
}

#[derive(Debug)]
pub struct CiteVoting {
    pub down: VoteButton,
    pub up: VoteButton,
    pub score: String,
    pub score_title: String,
    pub return_to: String,
}

#[derive(Debug, Serialize)]
pub struct VoteResult {
    pub score: String,
    pub score_title: String,
    pub vote: Option<CiteVoteType>,
    pub message: &'static str,
}

#[derive(Debug)]
pub struct Origin {
    pub url: String,
    pub title: String,
}

pub fn cite_view(ctx: &Ctx, cite: Cite, return_to: &str) -> CiteView {
    let doc_id = format!("cite-{}", cite.cite_id);
    let content = cf_markdown::render(&cite.cite, &markdown_config(ctx), Some(&doc_id), &[]);
    let origin = origin(ctx, &cite);
    let voting = voting(ctx, &cite, return_to);
    let edit_url = if EditCite::new(ctx.actor()).allowed() {
        Some(domain_paths::edit_cite_url(&ctx.config, cite.cite_id))
    } else {
        None
    };
    let delete = if DeleteCite::new(ctx.actor()).allowed() {
        Some(delete_action(ctx, &cite, return_to))
    } else {
        None
    };

    CiteView {
        cite,
        content,
        origin,
        voting,
        edit_url,
        delete,
    }
}

fn delete_action(ctx: &Ctx, cite: &Cite, return_to: &str) -> DeleteAction {
    let return_to = if return_to == domain_paths::cite_url(&ctx.config, cite.cite_id) {
        if cite.archived {
            domain_paths::cites_url(&ctx.config)
        } else {
            domain_paths::cites_voting_url(&ctx.config)
        }
    } else {
        return_to.to_owned()
    };

    DeleteAction {
        url: domain_paths::delete_cite_url(&ctx.config, cite.cite_id),
        return_to,
    }
}

fn voting(ctx: &Ctx, cite: &Cite, return_to: &str) -> Option<CiteVoting> {
    if !VoteCite::new(ctx.actor(), cite).allowed() {
        return None;
    }

    let url = domain_paths::cite_vote_url(&ctx.config, cite.cite_id);
    let own_vote = ctx.current_user.as_ref().and_then(|u| cite.vote_of(u.user_id));
    let score = format_score(cite.upvotes(), cite.downvotes());

    Some(CiteVoting {
        down: VoteButton {
            label: "negativ bewerten",
            url: url.clone(),
            class: "vote-down",
            pressed: own_vote == Some(CiteVoteType::Down),
        },
        up: VoteButton {
            label: "positiv bewerten",
            url,
            class: "vote-up",
            pressed: own_vote == Some(CiteVoteType::Up),
        },
        score_title: format_score_title(cite.upvotes(), cite.downvotes()),
        score,
        return_to: return_to.to_owned(),
    })
}

pub fn vote_result(ctx: &Ctx, cite: &Cite) -> VoteResult {
    VoteResult {
        score: format_score(cite.upvotes(), cite.downvotes()),
        score_title: format_score_title(cite.upvotes(), cite.downvotes()),
        vote: ctx.current_user.as_ref().and_then(|u| cite.vote_of(u.user_id)),
        message: "Die Bewertung wurde gespeichert.",
    }
}

fn origin(ctx: &Ctx, cite: &Cite) -> Option<Origin> {
    if cite.message_id.is_none() {
        return Some(Origin {
            url: cite.url.clone(),
            title: cite.url.clone(),
        });
    }

    let entry = cite.message.as_deref()?;

    if !message_visible(ctx, entry) {
        return None;
    }

    Some(Origin {
        url: helpers::message_url(ctx, &entry.thread, &entry.message),
        title: entry.message.subject.clone(),
    })
}

fn message_visible(ctx: &Ctx, entry: &MessageWithThread) -> bool {
    helpers::thread_forum(ctx, &entry.thread).is_some() && !entry.message.deleted && !entry.message.draft
}
