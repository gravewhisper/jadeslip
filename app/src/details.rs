use crate::library::{RevertedView, reshaped, take_dropped};
use crate::session::{Session, guarded};
use jadeslip_core::{
    BOOK_URL_PREFIX, Book, BookDetails, BookKey, CoverChange, Creator, ValidatedImage, key_hex,
    parse_key,
};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Arc, MutexGuard};
use tauri::{AppHandle, State};

pub const DETAILS_HOST: &str = "details";
const SHOWN_PATH: &str = "/current";
const PICKED_PATH: &str = "/picked";

struct Editing {
    token: u64,
    book: Arc<Book>,
    shown: Option<Vec<u8>>,
    picked: Option<ValidatedImage>,
    picks: u64,
}

#[derive(Default)]
pub struct Desk {
    issued: u64,
    editing: Option<Editing>,
}

impl Desk {
    pub fn picture(&self, path: &str) -> Option<Vec<u8>> {
        let editing = self.editing.as_ref()?;
        match path {
            SHOWN_PATH => editing.shown.clone(),
            PICKED_PATH => editing
                .picked
                .as_ref()
                .map(|image| image.preview().to_vec()),
            _ => None,
        }
    }

    fn editing(&mut self, token: u64) -> Result<&mut Editing, String> {
        self.editing
            .as_mut()
            .filter(|editing| editing.token == token)
            .ok_or_else(|| "These details are out of date. Open them again.".to_owned())
    }
}

fn desk(session: &Session) -> MutexGuard<'_, Desk> {
    session
        .details
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn no_message(error: jadeslip_core::Error) -> String {
    error.user_message()
}

fn picture_url(path: &str, version: &str) -> String {
    format!("{BOOK_URL_PREFIX}{DETAILS_HOST}{path}?v={version}")
}

fn book_for(session: &Session, key: Option<&str>) -> Result<Arc<Book>, String> {
    let Some(key) = key else {
        return session.book();
    };
    let key = parse_key(key).ok_or_else(|| "That book is not on the shelf.".to_owned())?;
    if let Ok(book) = session.book()
        && BookKey::of(&book.identity()) == key
        && session.on_shelf(&book)
    {
        return Ok(book);
    }
    session
        .shelf()?
        .shelved_book(key, "its details were not opened")
        .map(Arc::new)
        .map_err(no_message)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetailsView {
    token: u64,
    key: String,
    title: String,
    creators: Vec<String>,
    has_cover: bool,
    cover: Option<String>,
}

#[tauri::command(async)]
pub fn open_details(
    session: State<'_, Session>,
    key: Option<String>,
) -> Result<DetailsView, String> {
    guarded(|| {
        let book = book_for(&session, key.as_deref())?;
        let reader = book.read();
        let found = reader.details().map_err(no_message)?;
        let key = key_hex(BookKey::of(&book.identity()));
        let shown = if found.cover {
            reader.cover_thumbnail()
        } else {
            None
        };
        let mut desk = desk(&session);
        desk.issued += 1;
        let token = desk.issued;
        let cover = shown
            .as_ref()
            .map(|_| picture_url(SHOWN_PATH, &token.to_string()));
        desk.editing = Some(Editing {
            token,
            book,
            shown,
            picked: None,
            picks: 0,
        });
        Ok(DetailsView {
            token,
            key,
            title: found.title,
            creators: found.creators,
            has_cover: found.cover,
            cover,
        })
    })
}

#[tauri::command(async)]
pub fn close_details(session: State<'_, Session>, token: u64) {
    let mut desk = desk(&session);
    if desk
        .editing
        .as_ref()
        .is_some_and(|editing| editing.token == token)
    {
        desk.editing = None;
    }
}

#[derive(Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum PickView {
    Cancelled,
    Picked {
        url: String,
        width: u32,
        height: u32,
    },
}

fn take_picture(session: &Session, token: u64, path: &Path) -> Result<PickView, String> {
    desk(session).editing(token)?;
    let image = ValidatedImage::read(path).map_err(no_message)?;
    let (width, height) = image.size();
    let mut desk = desk(session);
    let editing = desk.editing(token)?;
    editing.picks += 1;
    editing.picked = Some(image);
    Ok(PickView::Picked {
        url: picture_url(PICKED_PATH, &format!("{token}-{}", editing.picks)),
        width,
        height,
    })
}

#[cfg(not(feature = "e2e"))]
fn pick_image_path(app: &AppHandle) -> Option<PathBuf> {
    native_image_dialog(app)
}

#[cfg(feature = "e2e")]
fn pick_image_path(app: &AppHandle) -> Option<PathBuf> {
    match crate::e2e::take_save_answer() {
        crate::e2e::SaveAnswer::Path(path) => Some(path),
        crate::e2e::SaveAnswer::Cancel => None,
        crate::e2e::SaveAnswer::RealDialog => native_image_dialog(app),
    }
}

fn native_image_dialog(app: &AppHandle) -> Option<PathBuf> {
    use tauri_plugin_dialog::DialogExt;
    app.dialog()
        .file()
        .set_title("Choose a cover picture")
        .add_filter(
            "JPEG or PNG picture",
            &["jpg", "jpeg", "png", "JPG", "JPEG", "PNG"],
        )
        .blocking_pick_file()
        .and_then(|picked| picked.into_path().ok())
}

#[tauri::command(async)]
pub fn pick_cover(
    app: AppHandle,
    session: State<'_, Session>,
    token: u64,
) -> Result<PickView, String> {
    guarded(|| {
        desk(&session).editing(token)?;
        let Some(path) = pick_image_path(&app) else {
            return Ok(PickView::Cancelled);
        };
        take_picture(&session, token, &path)
    })
}

#[tauri::command(async)]
pub fn drop_cover(session: State<'_, Session>, token: u64) -> Result<PickView, String> {
    guarded(|| {
        let Some(path) = take_dropped(&session).into_iter().next() else {
            return Ok(PickView::Cancelled);
        };
        take_picture(&session, token, &path)
    })
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CoverChoice {
    Keep,
    Picked,
    Remove,
}

#[derive(Deserialize)]
pub struct DetailsInput {
    title: String,
    creators: Vec<Creator>,
    cover: CoverChoice,
}

#[tauri::command(async)]
pub fn save_details(
    session: State<'_, Session>,
    token: u64,
    details: DetailsInput,
    shown: Option<u32>,
) -> Result<RevertedView, String> {
    guarded(|| {
        let mut desk = desk(&session);
        let editing = desk.editing(token)?;
        let cover = match details.cover {
            CoverChoice::Keep => CoverChange::Keep,
            CoverChoice::Remove => CoverChange::Remove,
            CoverChoice::Picked => CoverChange::Set(
                editing
                    .picked
                    .take()
                    .ok_or_else(|| "Choose the cover picture again.".to_owned())?,
            ),
        };
        let asked = BookDetails {
            title: details.title,
            creators: details.creators,
            cover,
        };
        let book = editing.book.clone();
        let before = book.read();
        let shown_name = shown
            .and_then(|ix| before.rows().get(ix as usize))
            .and_then(|row| row.href.clone());
        let saved = book.edit_details(&asked);
        if let CoverChange::Set(image) = asked.cover {
            editing.picked = Some(image);
        }
        let report = saved.map_err(no_message)?;
        desk.editing = None;
        drop(desk);
        reshaped(&session, &book, shown_name, report)
    })
}
