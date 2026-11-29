use std::collections::HashMap;

use data_management::RepoError;
use game_engine::{Chain, CreditId, MAX_USES, MoveAttempt, RecordingId, Song};
use uuid::Uuid;

use super::{CreditUseView, LinkView, SongCatalog, SongInfo};
use crate::api_types::{Credit, RecordingSummary};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SavedLink {
    pub(crate) recording_id: Uuid,
    pub(crate) credit_id: Uuid,
}

#[derive(Debug)]
pub(crate) enum HistoryError {
    Broken,
    Repo(RepoError),
}

impl From<RepoError> for HistoryError {
    fn from(err: RepoError) -> Self {
        HistoryError::Repo(err)
    }
}

pub(crate) struct ChainView {
    pub(crate) opening: RecordingSummary,
    pub(crate) links: Vec<LinkView>,
    pub(crate) credit_uses: Vec<CreditUseView>,
}

pub(crate) struct Songs<'a, C> {
    catalog: &'a C,
    found: HashMap<Uuid, Option<SongInfo>>,
}

impl<'a, C: SongCatalog> Songs<'a, C> {
    pub(crate) fn new(catalog: &'a C) -> Self {
        Songs {
            catalog,
            found: HashMap::new(),
        }
    }
    pub(crate) async fn find(&mut self, recording_id: Uuid) -> Result<Option<SongInfo>, RepoError> {
        if let Some(song) = self.found.get(&recording_id) {
            return Ok(song.clone());
        }
        let song = self.catalog.song(recording_id).await?;
        self.found.insert(recording_id, song.clone());
        Ok(song)
    }
    pub(crate) async fn replay(
        &mut self,
        opening: Uuid,
        links: &[SavedLink],
    ) -> Result<Chain, HistoryError> {
        let opening = self.saved(opening).await?;
        let mut chain = Chain::new(engine_song(&opening));
        for link in links {
            let song = self.saved(link.recording_id).await?;
            let attempt = MoveAttempt {
                song: engine_song(&song),
                selected_credit: CreditId(link.credit_id),
            };
            chain.apply(attempt).map_err(|_| HistoryError::Broken)?;
        }
        Ok(chain)
    }
    pub(crate) async fn chain_view(
        &mut self,
        opening: Uuid,
        links: &[SavedLink],
    ) -> Result<ChainView, HistoryError> {
        let opening = self.saved(opening).await?;
        let mut previous = opening.clone();
        let mut views = Vec::with_capacity(links.len());
        let mut used: HashMap<Uuid, u8> = HashMap::new();
        let mut first_used: Vec<Credit> = Vec::new();

        for (index, link) in links.iter().enumerate() {
            let song = self.saved(link.recording_id).await?;
            // The engine checked that the credit was on both songs when the move was
            // made, so look on the new song first and the previous song second.
            let credit = find_credit(&song, link.credit_id)
                .or_else(|| find_credit(&previous, link.credit_id))
                .ok_or(HistoryError::Broken)?;
            let count = used.entry(link.credit_id).or_insert(0);
            *count += 1;
            if *count == 1 {
                first_used.push(credit.clone());
            }
            views.push(LinkView {
                position: index as u32 + 1,
                recording: song.summary.clone(),
                credit,
                uses_after: *count,
            });
            previous = song;
        }

        let credit_uses = first_used
            .into_iter()
            .map(|credit| {
                let used = used.get(&credit.credit_id).copied().unwrap_or(0);
                CreditUseView {
                    credit,
                    used,
                    remaining: MAX_USES.saturating_sub(used),
                }
            })
            .collect();
        Ok(ChainView {
            opening: opening.summary,
            links: views,
            credit_uses,
        })
    }
    async fn saved(&mut self, recording_id: Uuid) -> Result<SongInfo, HistoryError> {
        self.find(recording_id).await?.ok_or(HistoryError::Broken)
    }
}

pub(crate) fn engine_song(song: &SongInfo) -> Song {
    Song::new(
        RecordingId(song.summary.id),
        song.credits.iter().map(|credit| CreditId(credit.credit_id)),
    )
}

fn find_credit(song: &SongInfo, credit_id: Uuid) -> Option<Credit> {
    song.credits
        .iter()
        .find(|credit| credit.credit_id == credit_id)
        .cloned()
}
