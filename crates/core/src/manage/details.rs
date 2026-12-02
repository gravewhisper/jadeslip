use super::toc_edit::DocEdits;
use super::{Package, clean_title, encode_text, with_ws, ws_start, xml_escape};
use crate::book::Reader;
use crate::chapter::decode_source;
use crate::cover::{CoverRef, ValidatedImage};
use crate::markup::{
    Attr, Event, SourceEdit, Span, attr_value, decode_attr, decode_text, local_name, scan, splice,
};
use crate::package::{TocSource, percent_encode_path, resolve_href};
use crate::zip::{EntryName, ReadAt};
use crate::{ChapterIx, Error, Limits};
use memchr::memmem;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const MAX_CREATORS: usize = 100;
const COVER_PROPERTY: &str = "cover-image";

pub struct BookDetails {
    pub title: String,
    pub creators: Vec<Creator>,
    pub cover: CoverChange,
}

#[derive(Clone, PartialEq, Eq, Debug, Deserialize)]
pub struct Creator {
    pub name: String,
    pub from: Option<u32>,
}

#[derive(Debug)]
pub enum CoverChange {
    Keep,
    Set(ValidatedImage),
    Remove,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct CurrentDetails {
    pub title: String,
    pub creators: Vec<String>,
    pub cover: bool,
}

#[derive(Default)]
pub(crate) struct CoverFacts {
    pub(crate) page: Option<ChapterIx>,
    pub(crate) shared: HashSet<EntryName>,
}

pub(crate) struct DetailsPlan {
    pub(crate) opf: Vec<u8>,
    pub(crate) docs: Vec<Vec<u8>>,
    pub(crate) writes: Vec<(EntryName, Vec<u8>)>,
    pub(crate) added: Vec<(EntryName, Vec<u8>)>,
    pub(crate) drops: Vec<EntryName>,
    pub(crate) page: Option<EntryName>,
    pub(crate) delta: i64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Title,
    Creator,
    Meta,
    Item,
    Reference,
}

struct Field {
    name: String,
    value: String,
    whole: Span,
    value_span: Span,
}

struct Element {
    kind: Kind,
    qname: String,
    open: Span,
    close: Option<Span>,
    fields: Vec<Field>,
    text: String,
}

impl Element {
    fn whole(&self) -> Span {
        Span {
            start: self.open.start,
            end: self.close.map_or(self.open.end, |close| close.end),
        }
    }

    fn content(&self) -> Option<Span> {
        self.close.map(|close| Span {
            start: self.open.end,
            end: close.start,
        })
    }

    fn field(&self, local: &str) -> Option<&Field> {
        self.fields
            .iter()
            .find(|field| local_name(&field.name).eq_ignore_ascii_case(local))
    }

    fn value(&self, local: &str) -> Option<&str> {
        self.field(local).map(|field| field.value.trim())
    }

    fn id(&self) -> Option<&str> {
        self.value("id").filter(|id| !id.is_empty())
    }

    fn refines(&self) -> Option<&str> {
        self.value("refines")
            .map(|target| target.trim_start_matches('#'))
    }

    fn prefix(&self) -> &str {
        &self.qname[..self.qname.len() - local_name(&self.qname).len()]
    }

    fn has_cover_property(&self) -> bool {
        self.value("properties").is_some_and(|value| {
            value
                .split_ascii_whitespace()
                .any(|token| token == COVER_PROPERTY)
        })
    }

    fn shown(&self) -> String {
        clean_title(&self.text)
    }
}

#[derive(Default, Clone, Copy)]
struct Container {
    close: Option<u32>,
    last: Option<Span>,
}

#[derive(Default)]
struct Opf {
    elements: Vec<Element>,
    metadata: Option<Container>,
    dc_layout: Option<Container>,
    extra: Option<Container>,
    guide: Option<Span>,
}

struct Frame {
    local: String,
    start: u32,
    element: Option<usize>,
}

fn fields(source: &str, attrs: &[Attr<'_>]) -> Vec<Field> {
    let bytes = source.as_bytes();
    attrs
        .iter()
        .map(|attr| {
            let start = attr.name.as_ptr() as usize - source.as_ptr() as usize;
            let end = attr.value_span.end as usize;
            let before = (attr.value_span.start as usize).checked_sub(1);
            let quoted = matches!(bytes.get(end), Some(b'"' | b'\''))
                && before.and_then(|at| bytes.get(at)) == bytes.get(end);
            Field {
                name: attr.name.to_owned(),
                value: decode_attr(attr.raw_value),
                whole: Span::new(start, if quoted { end + 1 } else { end }),
                value_span: attr.value_span,
            }
        })
        .collect()
}

fn scan_opf(source: &str, limits: &Limits) -> Result<Opf, Error> {
    let scanned = scan(source, limits)?;
    let mut opf = Opf::default();
    let mut path: Vec<Frame> = Vec::new();
    let mut capturing: Option<usize> = None;
    for event in &scanned.events {
        match event {
            Event::Open {
                name,
                attrs,
                span,
                self_closed,
            } => {
                let local = local_name(name);
                let parent = path.last().map(|frame| frame.local.as_str());
                let in_metadata = path.iter().any(|frame| frame.local == "metadata");
                let listed = matches!(parent, Some("metadata" | "dc-metadata" | "x-metadata"));
                let kind = match (local, parent) {
                    ("title", _) if in_metadata && listed && !self_closed => Some(Kind::Title),
                    ("creator", _) if in_metadata && listed && !self_closed => Some(Kind::Creator),
                    ("meta" | "link", _) if in_metadata && listed => Some(Kind::Meta),
                    ("item", Some("manifest")) => Some(Kind::Item),
                    ("reference", Some("guide")) => Some(Kind::Reference),
                    _ => None,
                };
                let element = kind.map(|kind| {
                    opf.elements.push(Element {
                        kind,
                        qname: (*name).to_owned(),
                        open: *span,
                        close: None,
                        fields: fields(source, attrs),
                        text: String::new(),
                    });
                    opf.elements.len() - 1
                });
                if *self_closed {
                    opf.last_child(parent, *span);
                    continue;
                }
                match local {
                    "metadata" if path.len() == 1 => opf.metadata = Some(Container::default()),
                    "dc-metadata" if in_metadata => opf.dc_layout = Some(Container::default()),
                    "x-metadata" if in_metadata => opf.extra = Some(Container::default()),
                    _ => {}
                }
                if capturing.is_none()
                    && matches!(kind, Some(Kind::Title | Kind::Creator | Kind::Meta))
                {
                    capturing = element;
                }
                path.push(Frame {
                    local: local.to_owned(),
                    start: span.start,
                    element,
                });
            }
            Event::Close { name, span } => {
                let local = local_name(name);
                let Some(at) = path.iter().rposition(|frame| frame.local == local) else {
                    continue;
                };
                let Some(frame) = path.drain(at..).next() else {
                    continue;
                };
                if let Some(index) = frame.element {
                    opf.elements[index].close = Some(*span);
                    if capturing == Some(index) {
                        capturing = None;
                    }
                }
                match local {
                    "metadata" if at == 1 => opf.close(Some("metadata"), span.start),
                    "dc-metadata" | "x-metadata" => opf.close(Some(local), span.start),
                    "guide" => {
                        opf.guide = Some(Span {
                            start: frame.start,
                            end: span.end,
                        })
                    }
                    _ => {}
                }
                let parent = path.last().map(|frame| frame.local.as_str());
                opf.last_child(
                    parent,
                    Span {
                        start: frame.start,
                        end: span.end,
                    },
                );
            }
            Event::Text { raw, .. } | Event::CData { raw, .. } => {
                if let Some(index) = capturing {
                    opf.elements[index].text.push_str(&decode_text(raw));
                }
            }
            Event::Other { .. } => {}
        }
    }
    Ok(opf)
}

impl Opf {
    fn container(&mut self, name: Option<&str>) -> Option<&mut Container> {
        match name {
            Some("metadata") => self.metadata.as_mut(),
            Some("dc-metadata") => self.dc_layout.as_mut(),
            Some("x-metadata") => self.extra.as_mut(),
            _ => None,
        }
    }

    fn last_child(&mut self, parent: Option<&str>, span: Span) {
        if let Some(container) = self.container(parent) {
            container.last = Some(span);
        }
    }

    fn close(&mut self, name: Option<&str>, at: u32) {
        if let Some(container) = self.container(name) {
            container.close = Some(at);
        }
    }

    fn of(&self, kind: Kind) -> impl Iterator<Item = &Element> {
        self.elements
            .iter()
            .filter(move |element| element.kind == kind)
    }

    fn role<'e>(&'e self, creator: &'e Element) -> Option<&'e str> {
        if let Some(role) = creator.value("role") {
            return Some(role);
        }
        let id = creator.id()?;
        self.of(Kind::Meta)
            .find(|meta| meta.refines() == Some(id) && meta.value("property") == Some("role"))
            .map(|meta| meta.text.trim())
    }

    fn authors(&self) -> Vec<&Element> {
        self.of(Kind::Creator)
            .filter(|creator| {
                self.role(creator)
                    .is_none_or(|role| role.eq_ignore_ascii_case("aut"))
            })
            .collect()
    }

    fn cover_metas(&self) -> impl Iterator<Item = &Element> {
        self.of(Kind::Meta)
            .filter(|meta| meta.value("name") == Some("cover"))
    }

    fn cover_items(&self, opf_name: &EntryName, current: Option<&CoverRef>) -> Vec<&Element> {
        let named: HashSet<&str> = self
            .cover_metas()
            .filter_map(|meta| meta.value("content"))
            .collect();
        self.of(Kind::Item)
            .filter(|item| {
                item.has_cover_property()
                    || item.id().is_some_and(|id| named.contains(id))
                    || current
                        .is_some_and(|cover| file_of(opf_name, item).as_ref() == Some(&cover.entry))
            })
            .collect()
    }

    fn cut_refines(&self, source: &str, target: &str, only: &[&str], edits: &mut DocEdits) {
        let mut targets = vec![(target.to_owned(), only)];
        let mut seen = HashSet::new();
        while let Some((target, only)) = targets.pop() {
            if !seen.insert(target.clone()) {
                continue;
            }
            for meta in self.of(Kind::Meta) {
                if meta.refines() != Some(target.as_str()) {
                    continue;
                }
                let property = meta.value("property").unwrap_or_default();
                if !only.is_empty() && !only.contains(&property) {
                    continue;
                }
                edits.cut(with_ws(source, meta.whole()));
                if let Some(id) = meta.id() {
                    targets.push((id.to_owned(), &[]));
                }
            }
        }
    }

    fn meta_spot(&self, source: &str) -> Result<(u32, String), Error> {
        let container = match (self.extra, self.dc_layout, self.metadata) {
            (Some(extra), _, _) => extra,
            (None, Some(_), _) => {
                return Err(refuse(
                    "This book's package uses an old metadata layout that Jadeslip cannot add to. The book was not changed.",
                ));
            }
            (None, None, Some(metadata)) => metadata,
            (None, None, None) => {
                return Err(refuse(
                    "This book's package has no metadata section. The book was not changed.",
                ));
            }
        };
        spot_in(source, container)
    }

    fn dc_spot(&self, source: &str) -> Result<(u32, String), Error> {
        match self.dc_layout.or(self.metadata) {
            Some(container) => spot_in(source, container),
            None => Err(refuse(
                "This book's package has no metadata section. The book was not changed.",
            )),
        }
    }
}

fn spot_in(source: &str, container: Container) -> Result<(u32, String), Error> {
    match (container.last, container.close) {
        (Some(last), _) => Ok((last.end, gap_before(source, last))),
        (None, Some(close)) => Ok((close, String::new())),
        (None, None) => Err(refuse(
            "This book's package metadata is damaged. The book was not changed.",
        )),
    }
}

fn gap_before(source: &str, span: Span) -> String {
    source[ws_start(source, span.start as usize)..span.start as usize].to_owned()
}

fn after(source: &str, element: &Element) -> (u32, String) {
    let whole = element.whole();
    (whole.end, gap_before(source, whole))
}

fn file_of(opf_name: &EntryName, item: &Element) -> Option<EntryName> {
    resolve_href(opf_name, item.value("href")?).ok().flatten()
}

fn refuse(why: &str) -> Error {
    Error::NotEditable(why.to_owned())
}

fn renamed(source: &str, element: &Element, name: &str) -> String {
    let whole = element.whole();
    if element.shown() == name {
        return source[whole.range()].to_owned();
    }
    let base = whole.start;
    let shift = |span: Span| Span {
        start: span.start - base,
        end: span.end - base,
    };
    let mut edits = Vec::new();
    if let Some(content) = element.content() {
        edits.push(SourceEdit {
            span: shift(content),
            text: xml_escape(name),
        });
    }
    if let Some(field) = element.field("file-as") {
        edits.push(SourceEdit {
            span: shift(with_ws(source, field.whole)),
            text: String::new(),
        });
    }
    splice(&source[whole.range()], edits)
}

fn rename_in_place(source: &str, opf: &Opf, element: &Element, name: &str, edits: &mut DocEdits) {
    if element.shown() == name {
        return;
    }
    if let Some(content) = element.content() {
        edits.swap(content, xml_escape(name));
    }
    if let Some(field) = element.field("file-as") {
        edits.cut(with_ws(source, field.whole));
    }
    if let Some(id) = element.id() {
        opf.cut_refines(source, id, &["file-as", "alternate-script"], edits);
    }
}

fn template_tag(
    source: &str,
    template: Option<&Element>,
    local: &str,
    extra: &str,
) -> (String, String) {
    let Some(template) = template else {
        return (format!("<dc:{local}{extra}>"), format!("</dc:{local}>"));
    };
    let prefix = template.prefix();
    let mut open = format!("<{prefix}{local}");
    for field in &template.fields {
        if field.name == "xmlns" || field.name.starts_with("xmlns:") {
            open.push(' ');
            open.push_str(&source[field.whole.range()]);
        }
    }
    open.push_str(extra);
    open.push('>');
    (open, format!("</{prefix}{local}>"))
}

enum NewRole {
    Plain,
    Attribute(String),
    Refine {
        prefix: String,
        scheme: Option<String>,
    },
}

fn new_role(opf: &Opf, authors: &[&Element]) -> NewRole {
    if let Some(field) = authors.iter().find_map(|author| author.field("role")) {
        return NewRole::Attribute(field.name.clone());
    }
    authors
        .iter()
        .filter_map(|author| author.id())
        .find_map(|id| {
            opf.of(Kind::Meta)
                .find(|meta| meta.refines() == Some(id) && meta.value("property") == Some("role"))
        })
        .map_or(NewRole::Plain, |meta| NewRole::Refine {
            prefix: meta.prefix().to_owned(),
            scheme: meta.value("scheme").map(str::to_owned),
        })
}

fn new_creator(
    source: &str,
    template: Option<&Element>,
    role: &NewRole,
    ids: &mut HashSet<String>,
    name: &str,
) -> (String, Option<String>) {
    let (extra, meta) = match role {
        NewRole::Plain => (String::new(), None),
        NewRole::Attribute(field) => (format!(" {field}=\"aut\""), None),
        NewRole::Refine { prefix, scheme } => {
            let id = (1..)
                .map(|number| format!("creator{number}"))
                .find(|id| !ids.contains(id))
                .unwrap_or_default();
            ids.insert(id.clone());
            let scheme = scheme
                .as_ref()
                .map(|scheme| format!(" scheme=\"{}\"", xml_escape(scheme)))
                .unwrap_or_default();
            (
                format!(" id=\"{id}\""),
                Some(format!(
                    "<{prefix}meta refines=\"#{id}\" property=\"role\"{scheme}>aut</{prefix}meta>"
                )),
            )
        }
    };
    let (open, close) = template_tag(source, template, "creator", &extra);
    (format!("{open}{}{close}", xml_escape(name)), meta)
}

struct Wanted {
    name: String,
    from: Option<usize>,
}

fn wanted_creators(opf: &Opf, creators: &[Creator]) -> Result<Vec<Wanted>, Error> {
    if creators.len() > MAX_CREATORS {
        return Err(refuse("A book can list at most 100 authors."));
    }
    let authors = opf.authors();
    let mut seen = HashSet::new();
    let mut wanted = Vec::with_capacity(creators.len());
    for creator in creators {
        let from = match creator.from {
            Some(from) => {
                let at = from as usize;
                if at >= authors.len() || !seen.insert(at) {
                    return Err(refuse(
                        "The book's authors changed while you were editing them. Open the details again.",
                    ));
                }
                Some(at)
            }
            None => None,
        };
        let name = clean_title(&creator.name);
        let unchanged = from.is_some_and(|at| authors[at].shown() == name);
        if name.is_empty() && !unchanged {
            return Err(refuse(
                "An author needs a name. Fill it in, or remove that author.",
            ));
        }
        wanted.push(Wanted { name, from });
    }
    Ok(wanted)
}

fn edit_title(source: &str, opf: &Opf, title: &str, edits: &mut DocEdits) -> Result<bool, Error> {
    match opf.of(Kind::Title).next() {
        Some(found) if found.shown() == title => Ok(false),
        Some(found) => {
            rename_in_place(source, opf, found, title, edits);
            for meta in opf.of(Kind::Meta) {
                if meta.value("name") == Some("calibre:title_sort") {
                    edits.cut(with_ws(source, meta.whole()));
                }
            }
            Ok(true)
        }
        None => {
            let template = opf.of(Kind::Creator).next();
            let (open, close) = template_tag(source, template, "title", "");
            let (at, gap) = opf.dc_spot(source)?;
            edits.insert(at, format!("{gap}{open}{}{close}", xml_escape(title)));
            Ok(true)
        }
    }
}

fn edit_creators(
    source: &str,
    opf: &Opf,
    taken: &[String],
    wanted: &[Wanted],
    edits: &mut DocEdits,
) -> Result<bool, Error> {
    let authors = opf.authors();
    let in_order = wanted.len() == authors.len()
        && wanted
            .iter()
            .enumerate()
            .all(|(at, entry)| entry.from == Some(at));
    if in_order {
        let mut changed = false;
        for (author, entry) in authors.iter().zip(wanted) {
            if author.shown() != entry.name {
                rename_in_place(source, opf, author, &entry.name, edits);
                changed = true;
            }
        }
        return Ok(changed);
    }
    let kept: HashSet<usize> = wanted.iter().filter_map(|entry| entry.from).collect();
    for (at, author) in authors.iter().enumerate() {
        let Some(id) = author.id() else { continue };
        if kept.contains(&at) {
            opf.cut_refines(source, id, &["display-seq"], edits);
        } else {
            opf.cut_refines(source, id, &[], edits);
        }
    }
    for entry in wanted {
        if let Some(from) = entry.from
            && authors[from].shown() != entry.name
            && let Some(id) = authors[from].id()
        {
            opf.cut_refines(source, id, &["file-as", "alternate-script"], edits);
        }
    }
    let template = authors
        .first()
        .copied()
        .or_else(|| opf.of(Kind::Creator).next())
        .or_else(|| opf.of(Kind::Title).next());
    let kept_authors: Vec<&Element> = wanted
        .iter()
        .filter_map(|entry| entry.from.map(|from| authors[from]))
        .collect();
    let role = new_role(
        opf,
        if kept_authors.is_empty() {
            &authors
        } else {
            &kept_authors
        },
    );
    let mut ids: HashSet<String> = taken.iter().cloned().collect();
    let made: Vec<(String, Option<String>)> = wanted
        .iter()
        .map(|entry| match entry.from {
            Some(from) => (renamed(source, authors[from], &entry.name), None),
            None => new_creator(source, template, &role, &mut ids, &entry.name),
        })
        .collect();
    let render = |at: usize, gap: &str| match &made[at] {
        (creator, Some(meta)) => format!("{creator}{gap}{meta}"),
        (creator, None) => creator.clone(),
    };
    for (slot, author) in authors.iter().enumerate() {
        match wanted.get(slot) {
            Some(entry) if entry.from == Some(slot) => {
                if author.shown() != entry.name {
                    if let Some(content) = author.content() {
                        edits.swap(content, xml_escape(&entry.name));
                    }
                    if let Some(field) = author.field("file-as") {
                        edits.cut(with_ws(source, field.whole));
                    }
                }
            }
            Some(_) => edits.swap(
                author.whole(),
                render(slot, &gap_before(source, author.whole())),
            ),
            None => edits.cut(with_ws(source, author.whole())),
        }
    }
    if wanted.len() > authors.len() {
        let (at, gap) = match authors
            .last()
            .copied()
            .or_else(|| opf.of(Kind::Creator).last())
            .or_else(|| opf.of(Kind::Title).last())
        {
            Some(anchor) => after(source, anchor),
            None => opf.dc_spot(source)?,
        };
        for slot in authors.len()..wanted.len() {
            edits.insert(at, format!("{gap}{}", render(slot, &gap)));
        }
    }
    Ok(true)
}

fn set_properties(source: &str, item: &Element, cover: bool, edits: &mut DocEdits) {
    if item.has_cover_property() == cover {
        return;
    }
    let field = item.field("properties");
    let mut tokens: Vec<&str> = field
        .map(|field| field.value.split_ascii_whitespace().collect())
        .unwrap_or_default();
    tokens.retain(|token| *token != COVER_PROPERTY);
    if cover {
        tokens.push(COVER_PROPERTY);
    }
    match field {
        Some(field) if tokens.is_empty() => edits.cut(with_ws(source, field.whole)),
        Some(field) => edits.swap(field.value_span, xml_escape(&tokens.join(" "))),
        None => {
            let tag = &source[item.open.range()];
            let mut at = item.open.end as usize - 1;
            if tag.ends_with("/>") {
                at -= 1;
            }
            let at = ws_start(source, at);
            edits.insert(at as u32, format!(" properties=\"{COVER_PROPERTY}\""));
        }
    }
}

fn point_meta(source: &str, opf: &Opf, id: &str, edits: &mut DocEdits) -> Result<(), Error> {
    let metas: Vec<&Element> = opf.cover_metas().collect();
    let Some((first, rest)) = metas.split_first() else {
        let qname = opf
            .of(Kind::Meta)
            .find(|meta| local_name(&meta.qname) == "meta")
            .map_or_else(|| "meta".to_owned(), |meta| meta.qname.clone());
        let (at, gap) = opf.meta_spot(source)?;
        edits.insert(
            at,
            format!(
                "{gap}<{qname} name=\"cover\" content=\"{}\"/>",
                xml_escape(id)
            ),
        );
        return Ok(());
    };
    match first.field("content") {
        Some(field) if field.value.trim() == id => {}
        Some(field) => edits.swap(field.value_span, xml_escape(id)),
        None => edits.swap(
            first.whole(),
            format!(
                "<{} name=\"cover\" content=\"{}\"/>",
                first.qname,
                xml_escape(id)
            ),
        ),
    }
    for meta in rest {
        edits.cut(with_ws(source, meta.whole()));
    }
    Ok(())
}

pub(crate) fn is_text_type(media_type: &str) -> bool {
    let media_type = media_type.trim().to_ascii_lowercase();
    media_type.starts_with("text/") || media_type.contains("html") || media_type.contains("xml")
}

pub(crate) fn is_cover_only(
    source: &str,
    name: &EntryName,
    covers: &HashSet<EntryName>,
    limits: &Limits,
) -> bool {
    let Ok(scanned) = scan(source, limits) else {
        return false;
    };
    let mut in_body = false;
    let mut pictures = 0;
    for event in &scanned.events {
        match event {
            Event::Open {
                name: tag, attrs, ..
            } => {
                let local = local_name(tag).to_ascii_lowercase();
                if local == "body" {
                    in_body = true;
                }
                if !in_body {
                    continue;
                }
                let target = match local.as_str() {
                    "img" => attr_value(attrs, "src"),
                    "image" => attr_value(attrs, "href"),
                    "video" | "audio" | "iframe" | "object" | "embed" | "canvas" | "math"
                    | "input" | "textarea" | "select" | "button" => return false,
                    _ => None,
                };
                if let Some(target) = target {
                    match resolve_href(name, &target) {
                        Ok(Some(file)) if covers.contains(&file) => pictures += 1,
                        _ => return false,
                    }
                }
            }
            Event::Text { raw, .. } if in_body && !decode_text(raw).trim().is_empty() => {
                return false;
            }
            Event::CData { .. } if in_body => return false,
            _ => {}
        }
    }
    pictures > 0
}

impl<R: ReadAt> Reader<R> {
    pub fn details(&self) -> Result<CurrentDetails, Error> {
        let opf = scan_opf(&self.opf().source, &self.limits())?;
        Ok(CurrentDetails {
            title: opf
                .of(Kind::Title)
                .next()
                .map(Element::shown)
                .unwrap_or_default(),
            creators: opf.authors().into_iter().map(Element::shown).collect(),
            cover: self.summary().cover.is_some(),
        })
    }
}

pub(crate) fn cover_facts<R: ReadAt>(
    head: &Reader<R>,
    package: &Package<'_>,
    current: Option<&CoverRef>,
    limits: &Limits,
) -> Result<CoverFacts, Error> {
    let opf = scan_opf(&package.opf.source, limits)?;
    let covers: HashSet<EntryName> = opf
        .cover_items(package.opf_name, current)
        .into_iter()
        .filter(|item| {
            item.value("media-type")
                .is_some_and(|kind| kind.to_ascii_lowercase().starts_with("image/"))
        })
        .filter_map(|item| file_of(package.opf_name, item))
        .collect();
    if covers.is_empty() {
        return Ok(CoverFacts::default());
    }
    let row_of = |file: &EntryName| {
        package
            .rows
            .iter()
            .position(|row| row.href.as_ref() == Some(file))
    };
    let mut candidates: Vec<usize> = package.rows.first().map(|_| 0).into_iter().collect();
    for reference in opf.of(Kind::Reference) {
        if !reference
            .value("type")
            .is_some_and(|kind| kind.eq_ignore_ascii_case("cover"))
        {
            continue;
        }
        let href = reference.value("href").unwrap_or_default();
        let path = href.split('#').next().unwrap_or_default();
        if let Ok(Some(file)) = resolve_href(package.opf_name, path)
            && let Some(row) = row_of(&file)
            && !candidates.contains(&row)
        {
            candidates.push(row);
        }
    }
    let read = |name: &EntryName| -> Result<Option<Vec<u8>>, Error> {
        let Some(entry) = head.zip().entry(name) else {
            return Ok(None);
        };
        match head.zip().read_entry(head.source(), entry, limits) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error @ Error::Io(_)) => Err(error),
            Err(_) => Ok(None),
        }
    };
    let mut page = None;
    for row in candidates {
        let Some(name) = package.rows[row].href.as_ref() else {
            continue;
        };
        if let Some(bytes) = read(name)? {
            let (source, _) = decode_source(bytes);
            if is_cover_only(&source, name, &covers, limits) {
                page = Some(row);
                break;
            }
        }
    }
    let page_file = page.and_then(|row| package.rows[row].href.clone());
    let needles: Vec<(&EntryName, Vec<String>)> = covers
        .iter()
        .map(|cover| {
            let base = cover.as_str().rsplit('/').next().unwrap_or_default();
            let mut words = vec![base.to_owned(), percent_encode_path(base)];
            words.dedup();
            (cover, words)
        })
        .collect();
    let mut shared = HashSet::new();
    for (item, file) in package.opf.manifest.iter().zip(&package.item_files) {
        let Some(file) = file else { continue };
        if Some(file) == page_file.as_ref()
            || file == package.opf_name
            || covers.contains(file)
            || !is_text_type(&item.media_type)
        {
            continue;
        }
        if shared.len() == covers.len() {
            break;
        }
        let Some(bytes) = read(file)? else {
            shared.extend(covers.iter().cloned());
            break;
        };
        for (cover, words) in &needles {
            if words
                .iter()
                .any(|word| memmem::find(&bytes, word.as_bytes()).is_some())
            {
                shared.insert((*cover).clone());
            }
        }
    }
    Ok(CoverFacts {
        page: page.map(|row| ChapterIx(row as u32)),
        shared,
    })
}

impl Package<'_> {
    pub(crate) fn plan_details(
        &self,
        details: &BookDetails,
        current: Option<&CoverRef>,
        facts: &CoverFacts,
    ) -> Result<DetailsPlan, Error> {
        let title = clean_title(&details.title);
        if title.is_empty() {
            return Err(refuse("A book needs a title."));
        }
        let mut plan = DetailsPlan {
            opf: Vec::new(),
            docs: Vec::new(),
            writes: Vec::new(),
            added: Vec::new(),
            drops: Vec::new(),
            page: None,
            delta: 0,
        };
        let mut keep_all = false;
        let mut source = self.opf.source.clone();
        let mut docs: Vec<String> = self.docs.iter().map(|doc| doc.toc.source.clone()).collect();
        if let (CoverChange::Remove, Some(page)) = (&details.cover, facts.page) {
            match self.plan_delete(&[page]) {
                Ok(deleted) if !deleted.removed.is_empty() => {
                    plan.delta = deleted.delta;
                    plan.page = deleted.removed.first().cloned();
                    plan.drops.extend(deleted.removed);
                    source = decode_source(deleted.opf).0;
                    docs = deleted
                        .docs
                        .into_iter()
                        .map(|bytes| decode_source(bytes).0)
                        .collect();
                }
                _ => keep_all = true,
            }
        }
        let opf = scan_opf(&source, &self.limits)?;
        let wanted = wanted_creators(&opf, &details.creators)?;
        let mut edits = DocEdits::default();
        let title_changed = edit_title(&source, &opf, &title, &mut edits)?;
        let authors_changed = edit_creators(&source, &opf, &self.opf.ids, &wanted, &mut edits)?;
        match &details.cover {
            CoverChange::Keep => {}
            CoverChange::Set(image) => {
                self.set_cover(&source, &opf, image, current, &mut edits, &mut plan)?
            }
            CoverChange::Remove => {
                let keep = |file: &EntryName| keep_all || facts.shared.contains(file);
                self.remove_cover(&source, &opf, current, keep, &mut edits, &mut plan);
            }
        }
        plan.opf = encode_text(self.opf.text_form, splice(&source, edits.finish()));
        let names: Vec<String> = wanted.into_iter().map(|entry| entry.name).collect();
        for (doc, text) in self.docs.iter().zip(docs) {
            let text = if doc.toc.kind == TocSource::Ncx {
                ncx_details(
                    text,
                    title_changed.then_some(title.as_str()),
                    authors_changed.then_some(names.as_slice()),
                    &self.limits,
                )?
            } else {
                text
            };
            plan.docs.push(encode_text(doc.toc.text_form, text));
        }
        Ok(plan)
    }

    fn set_cover(
        &self,
        source: &str,
        opf: &Opf,
        image: &ValidatedImage,
        current: Option<&CoverRef>,
        edits: &mut DocEdits,
        plan: &mut DetailsPlan,
    ) -> Result<(), Error> {
        let epub3 = self.opf.version.trim().starts_with('3');
        let items: Vec<&Element> = opf.of(Kind::Item).collect();
        let target = match current {
            Some(cover) => {
                let found = items
                    .iter()
                    .position(|item| file_of(self.opf_name, item).as_ref() == Some(&cover.entry))
                    .ok_or_else(|| {
                        refuse("This book's cover could not be found. The book was not changed.")
                    })?;
                plan.writes
                    .push((cover.entry.clone(), image.encoded_as(cover.format)?));
                Some(found)
            }
            None => None,
        };
        let id = match target {
            Some(found) => items[found]
                .id()
                .ok_or_else(|| refuse("This book's cover has no id. The book was not changed."))?
                .to_owned(),
            None => {
                if !opf.cover_items(self.opf_name, None).is_empty() {
                    return Err(refuse(
                        "This book's cover is a kind of picture Jadeslip cannot replace. Remove the cover first, then set a new one.",
                    ));
                }
                let (name, href, id) = self.fresh_cover(image.format().extension());
                let properties = if epub3 {
                    format!(" properties=\"{COVER_PROPERTY}\"")
                } else {
                    String::new()
                };
                let (at, gap) = match items.last() {
                    Some(last) => after(source, last),
                    None => (self.opf.manifest_end, String::new()),
                };
                edits.insert(
                    at,
                    format!(
                        "{gap}<{}item id=\"{id}\" href=\"{href}\" media-type=\"{}\"{properties}/>",
                        self.opf.prefix,
                        image.format().media_type()
                    ),
                );
                plan.added.push((name, image.encoded_as(image.format())?));
                id
            }
        };
        if epub3 {
            for (at, item) in items.iter().enumerate() {
                set_properties(source, item, Some(at) == target, edits);
            }
        }
        point_meta(source, opf, &id, edits)
    }

    fn remove_cover(
        &self,
        source: &str,
        opf: &Opf,
        current: Option<&CoverRef>,
        keep: impl Fn(&EntryName) -> bool,
        edits: &mut DocEdits,
        plan: &mut DetailsPlan,
    ) {
        for meta in opf.cover_metas() {
            edits.cut(with_ws(source, meta.whole()));
        }
        let references: Vec<&Element> = opf.of(Kind::Reference).collect();
        let is_cover = |reference: &Element| {
            reference
                .value("type")
                .is_some_and(|kind| kind.eq_ignore_ascii_case("cover"))
        };
        for reference in references.iter().filter(|found| is_cover(found)) {
            edits.cut(with_ws(source, reference.whole()));
        }
        if !references.is_empty()
            && references.iter().all(|found| is_cover(found))
            && let Some(guide) = opf.guide
        {
            edits.cut(with_ws(source, guide));
        }
        for item in opf.of(Kind::Item) {
            set_properties(source, item, false, edits);
        }
        let in_spine: HashSet<&str> = self
            .opf
            .spine
            .iter()
            .map(|row| row.idref.as_str())
            .collect();
        let fallbacks: HashSet<&str> = opf
            .of(Kind::Item)
            .filter_map(|item| item.value("fallback"))
            .collect();
        for item in opf.cover_items(self.opf_name, current) {
            let Some(id) = item.id() else { continue };
            let picture = item
                .value("media-type")
                .is_some_and(|kind| kind.to_ascii_lowercase().starts_with("image/"));
            let file = file_of(self.opf_name, item);
            let shared = file.as_ref().is_some_and(&keep);
            if !picture || shared || in_spine.contains(id) || fallbacks.contains(id) {
                continue;
            }
            edits.cut(with_ws(source, item.whole()));
            opf.cut_refines(source, id, &[], edits);
            if let Some(file) = file
                && self.names.contains(&file)
                && !plan.drops.contains(&file)
            {
                plan.drops.push(file);
            }
        }
    }

    fn fresh_cover(&self, extension: &str) -> (EntryName, String, String) {
        let dir = self
            .opf_name
            .as_str()
            .rsplit_once('/')
            .map_or(String::new(), |(dir, _)| format!("{dir}/"));
        let taken: HashSet<String> = self
            .names
            .iter()
            .chain(&self.reserved_names)
            .map(|name| name.as_str().to_lowercase())
            .collect();
        let ids: HashSet<&str> = self.opf.ids.iter().map(String::as_str).collect();
        let mut number = 1;
        loop {
            let suffix = if number == 1 {
                String::new()
            } else {
                format!("-{number}")
            };
            let file = format!("cover{suffix}.{extension}");
            let id = format!("cover-image{suffix}");
            let path = format!("{dir}{file}");
            if !taken.contains(&path.to_lowercase())
                && !ids.contains(id.as_str())
                && let Ok(name) = EntryName::parse(&path)
            {
                return (name, percent_encode_path(&file), id);
            }
            number += 1;
        }
    }
}

fn ncx_details(
    source: String,
    title: Option<&str>,
    authors: Option<&[String]>,
    limits: &Limits,
) -> Result<String, Error> {
    if title.is_none() && authors.is_none() {
        return Ok(source);
    }
    let scanned = scan(&source, limits)?;
    let mut path: Vec<(String, Span)> = Vec::new();
    let mut title_text = None;
    let mut runs: Vec<Span> = Vec::new();
    let mut prefix = String::new();
    for event in &scanned.events {
        match event {
            Event::Open {
                name,
                span,
                self_closed,
                ..
            } => {
                let local = local_name(name);
                if local == "docAuthor" && runs.is_empty() {
                    prefix = name[..name.len() - local.len()].to_owned();
                }
                if *self_closed {
                    if local == "docAuthor" {
                        runs.push(*span);
                    }
                    continue;
                }
                path.push((local.to_owned(), *span));
            }
            Event::Close { name, span } => {
                let local = local_name(name);
                let Some(at) = path.iter().rposition(|(open, _)| open == local) else {
                    continue;
                };
                let parent = at.checked_sub(1).map(|up| path[up].0.as_str());
                let open = path[at].1;
                if local == "text" && parent == Some("docTitle") && title_text.is_none() {
                    title_text = Some(Span {
                        start: open.end,
                        end: span.start,
                    });
                }
                path.truncate(at);
                if local == "docAuthor" {
                    runs.push(Span {
                        start: open.start,
                        end: span.end,
                    });
                }
            }
            _ => {}
        }
    }
    drop(scanned);
    let mut edits = DocEdits::default();
    if let (Some(title), Some(span)) = (title, title_text) {
        edits.swap(span, xml_escape(title));
    }
    if let (Some(authors), Some(first), Some(last)) = (authors, runs.first(), runs.last()) {
        let whole = Span {
            start: first.start,
            end: last.end,
        };
        if authors.is_empty() {
            edits.cut(with_ws(&source, whole));
        } else {
            let gap = gap_before(&source, whole);
            let rendered: Vec<String> = authors
                .iter()
                .map(|name| {
                    format!(
                        "<{prefix}docAuthor><{prefix}text>{}</{prefix}text></{prefix}docAuthor>",
                        xml_escape(name)
                    )
                })
                .collect();
            edits.swap(whole, rendered.join(&gap));
        }
    }
    Ok(splice(&source, edits.finish()))
}

#[cfg(test)]
mod tests;
