use crate::book::{ChapterRow, Reader};
use crate::cover::has_property;
use crate::package::resolve_href;
use crate::sanitize::ChapterKind;
use crate::zip::ReadAt;
use crate::{ChapterIx, Error};

impl<R: ReadAt> Reader<R> {
    pub fn start_chapter(&self) -> Result<ChapterIx, Error> {
        let named = self.named_cover_page();
        let spine = &self.opf().spine;
        let in_order = |row: &&ChapterRow| spine[row.ix.0 as usize].linear || Some(row.ix) == named;
        let present = self.rows().iter().filter(|row| row.rev.is_some());
        let mut order = present
            .clone()
            .filter(in_order)
            .chain(present.filter(|row| !in_order(row)))
            .map(|row| row.ix)
            .peekable();
        let first = order.peek().copied().unwrap_or(ChapterIx(0));
        Ok(order.find(|ix| !self.is_blank(*ix)).unwrap_or(first))
    }

    pub fn reading_order(&self) -> impl Iterator<Item = &ChapterRow> {
        let cover = self.named_cover_page();
        self.rows()
            .iter()
            .filter(move |row| row.linear_ordinal.is_some() || Some(row.ix) == cover)
    }

    pub fn neighbour(&self, ix: ChapterIx, forward: bool) -> Option<ChapterIx> {
        let mut order = self.reading_order().map(|row| row.ix);
        if forward {
            order.find(|other| *other > ix)
        } else {
            order.take_while(|other| *other < ix).last()
        }
    }

    pub(crate) fn named_cover_page(&self) -> Option<ChapterIx> {
        let opf = self.opf();
        let epub3 = opf.version.starts_with('3');
        if epub3 && opf.spine.len() < 2 {
            return None;
        }
        let title_page = opf
            .manifest
            .iter()
            .find(|item| has_property(&item.properties, "calibre:title-page"))
            .filter(|_| epub3);
        if let Some(item) = title_page {
            let at = opf.spine.iter().position(|row| row.idref == item.id)?;
            return Some(ChapterIx(at as u32));
        }
        let guide = opf.guide.iter().find(|reference| reference.cover)?;
        let first = self.rows().first()?.href.as_ref()?;
        (resolve_href(self.opf_name(), &guide.href).ok()?.as_ref() == Some(first))
            .then_some(ChapterIx(0))
    }

    fn is_blank(&self, ix: ChapterIx) -> bool {
        self.sanitized(ix)
            .is_ok_and(|(sanitized, ..)| sanitized.kind == ChapterKind::Empty)
    }
}

#[cfg(test)]
mod tests;
