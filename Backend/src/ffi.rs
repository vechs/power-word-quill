use crate::{archive, campaigns, invalid, references, StorageResult};
use serde::Deserialize;
use serde_json::{json, Value};
use std::ffi::{c_char, CStr, CString};
use std::path::{Path, PathBuf};
use std::slice;
use uuid::Uuid;

#[derive(Deserialize)]
struct ReferenceImport {
    path: PathBuf,
    pdf_pages: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum Request {
    Foundry { input: Value },
    VaultInitialize {
        vault: PathBuf,
    },
    VaultScan {
        folder: PathBuf,
        vault: Option<PathBuf>,
        previous: Option<String>,
    },
    VaultSync {
        folder: PathBuf,
        vault: Option<PathBuf>,
        token: String,
        pdfs: std::collections::HashMap<PathBuf, Vec<String>>,
    },
    InheritChapters {
        folder: PathBuf,
        sources: Vec<Uuid>,
        staged: PathBuf,
        session: Uuid,
        remapped: std::collections::BTreeMap<Uuid, Uuid>,
    },
    Chapters {
        input: Value,
    },
    MergeTracks {
        output: PathBuf,
        parts: Vec<(PathBuf, u64)>,
    },
    DefaultRoot,
    UndoGroup {
        folder: PathBuf,
        session: Uuid,
        group: Uuid,
    },
    RevisionHistory {
        folder: PathBuf,
        session: Uuid,
        id: Uuid,
    },
    RevisionMerge {
        folder: PathBuf,
        session: Uuid,
        ids: Vec<Uuid>,
    },
    RevisionRestore {
        folder: PathBuf,
        session: Uuid,
        id: Uuid,
        seq: u64,
        expected: u64,
    },
    RenameSession {
        folder: PathBuf,
        session: Uuid,
        name: String,
    },
    ZipImport {
        root: PathBuf,
        path: PathBuf,
    },
    CampaignList {
        root: PathBuf,
    },
    CampaignCreate {
        root: PathBuf,
        name: String,
        server_name: String,
    },
    CampaignUpdate {
        root: PathBuf,
        id: Uuid,
        name: String,
        server_name: String,
        channel_members: Vec<String>,
        #[serde(default)]
        default_actors: Option<std::collections::BTreeMap<String, String>>,
    },
    ActorState {
        folder: PathBuf,
        session: Option<Uuid>,
        inherit: Option<Uuid>,
        #[serde(default)]
        action: String,
        #[serde(default)]
        name: String,
        #[serde(default)]
        group: String,
    },
    ReferenceToggle {
        folder: PathBuf,
        id: Uuid,
    },
    EmptyBin {
        folder: PathBuf,
    },
    Assistant {
        input: Value,
    },
    ReferenceLoad {
        folder: PathBuf,
    },
    ReferenceImport {
        folder: PathBuf,
        files: Vec<ReferenceImport>,
    },
    ReferenceRename {
        folder: PathBuf,
        id: Uuid,
        title: String,
    },
    ReviewScan {
        folder: PathBuf,
        entries: Vec<crate::review::Entry>,
        speakers: Vec<String>,
        actors: Vec<String>,
    },
    ReviewMark {
        folder: PathBuf,
        entry: crate::review::Entry,
    },
    #[cfg(feature = "whisper")]
    Rewhisper {
        ffmpeg: PathBuf,
        model: PathBuf,
        use_gpu: bool,
        clip: crate::rewhisper::Clip,
        #[serde(default)]
        review_gap: bool,
    },
    MigrateLegacy {
        root: PathBuf,
        archive: PathBuf,
        feeds: PathBuf,
    },
    Relocate {
        source: PathBuf,
        destination: PathBuf,
    },
    Directory {
        path: PathBuf,
    },
    ReadJson {
        path: PathBuf,
    },
    WriteJson {
        path: PathBuf,
        value: Value,
    },
    CompleteLines {
        path: PathBuf,
    },
    ArchiveLoad {
        folder: PathBuf,
    },
    ListPackages {
        folder: PathBuf,
    },
    PreparePackage {
        folder: PathBuf,
        session: Uuid,
    },
    MoveSession {
        folder: PathBuf,
        session: Uuid,
        to_bin: bool,
    },
    AppendLine {
        folder: PathBuf,
        session: Uuid,
        line: Value,
    },
}

fn dispatch(request: Request) -> StorageResult<Value> {
    let value = match request {
        Request::RenameSession {
            folder,
            session,
            name,
        } => json!(archive::rename_session(&folder, session, &name)?),
        Request::ZipImport { root, path } => json!(crate::transfer::import(&root, &path)?),
        Request::RevisionHistory {
            folder,
            session,
            id,
        } => json!(crate::revisions::history(&folder, session, id)?),
        Request::RevisionMerge {
            folder,
            session,
            ids,
        } => json!(crate::revisions::merge(&folder, session, &ids)?),
        Request::RevisionRestore {
            folder,
            session,
            id,
            seq,
            expected,
        } => json!(crate::revisions::restore(
            &folder, session, id, seq, expected
        )?),
        Request::MergeTracks { output, parts } => {
            json!(crate::recording::merge_tracks(&output, &parts)?)
        }
        Request::UndoGroup {
            folder,
            session,
            group,
        } => json!(crate::revisions::undo_group(&folder, session, group)?),
        Request::InheritChapters {
            folder,
            sources,
            staged,
            session,
            remapped,
        } => {
            crate::chapters::inherit(&folder, &sources, &staged, session, &remapped)?;
            json!(true)
        }
        Request::Foundry { input } => crate::foundry::request(input)?,
        Request::Chapters { input } => crate::chapters::request(input)?,
        Request::DefaultRoot => json!(campaigns::default_root()?),
        Request::CampaignList { root } => json!(campaigns::load(&root)?),
        Request::CampaignCreate {
            root,
            name,
            server_name,
        } => json!(campaigns::create(&root, name, server_name)?),
        Request::CampaignUpdate {
            root,
            id,
            name,
            server_name,
            channel_members,
            default_actors,
        } => json!(campaigns::update_roster(
            &root,
            id,
            name,
            server_name,
            channel_members,
            default_actors
        )?),
        Request::ActorState {
            folder,
            session,
            inherit,
            action,
            name,
            group,
        } => json!(crate::actors::state(
            &folder, session, inherit, &action, &name, &group
        )?),
        Request::ReferenceToggle { folder, id } => {
            json!(references::Library::toggle(&folder, id)?.documents)
        }
        Request::EmptyBin { folder } => {
            archive::empty_bin(&folder)?;
            json!(true)
        }
        Request::Assistant { input } => crate::assistant::request(input)?,
        Request::VaultInitialize { vault } => {
            crate::obsidian::initialize(&vault)?;
            json!(true)
        }
        Request::VaultScan {
            folder,
            vault,
            previous,
        } => {
            let scan = crate::vault_refs::Inventory::scan(vault.as_deref())?;
            let token = scan.token();
            if previous.as_ref() == Some(&token) {
                Value::Null
            } else {
                json!({"token":token,"pdfs":scan.pending_pdfs(&folder)?})
            }
        }
        Request::VaultSync {
            folder,
            vault,
            token,
            mut pdfs,
        } => {
            let scan = crate::vault_refs::Inventory::scan(vault.as_deref())?;
            if scan.token() != token {
                Value::Null
            } else {
                json!(scan.sync(&folder, |path| pdfs
                    .remove(path)
                    .ok_or_else(|| invalid("Cannot read PDF.")))?)
            }
        }
        Request::ReferenceLoad { folder } => json!(references::Library::load(&folder)?.documents),
        Request::ReferenceImport { folder, files } => {
            let documents = files
                .into_iter()
                .map(|file| references::Document::import(&file.path, file.pdf_pages))
                .collect::<StorageResult<Vec<_>>>()?;
            json!(references::Library::append(&folder, documents)?.documents)
        }
        Request::ReferenceRename { folder, id, title } => {
            json!(references::Library::rename(&folder, id, &title)?.documents)
        }
        Request::ReviewScan {
            folder,
            entries,
            speakers,
            actors,
        } => {
            let library = references::Library::load(&folder)?;
            json!(crate::review::scan(
                &folder, &entries, &speakers, &actors, &library
            )?)
        }
        Request::ReviewMark { folder, entry } => {
            crate::review::mark(&folder, &entry)?;
            json!(true)
        }
        #[cfg(feature = "whisper")]
        Request::Rewhisper {
            ffmpeg,
            model,
            use_gpu,
            clip,
            review_gap,
        } => {
            use crate::whisper::Acceleration;
            let acceleration = if use_gpu {
                Acceleration::Auto
            } else {
                Acceleration::Cpu
            };
            let result = crate::rewhisper::review(
                || std::process::Command::new(&ffmpeg),
                &model,
                acceleration,
                clip,
                review_gap,
            )?;
            if review_gap {
                json!(result)
            } else {
                json!(result.text)
            }
        }
        Request::MigrateLegacy {
            root,
            archive,
            feeds,
        } => {
            campaigns::migrate_legacy(&root, &archive, &feeds)?;
            json!(true)
        }
        Request::Relocate {
            source,
            destination,
        } => {
            campaigns::relocate(&source, &destination)?;
            json!(true)
        }
        Request::Directory { path } => {
            archive::directory(&path)?;
            json!(true)
        }
        Request::ReadJson { path } => archive::read_json(&path)?,
        Request::WriteJson { path, value } => {
            archive::write_json(&path, &value)?;
            json!(true)
        }
        Request::CompleteLines { path } => json!(archive::read_complete_lines(&path)?),
        Request::ArchiveLoad { folder } => json!(archive::load(&folder)?),
        Request::ListPackages { folder } => json!(archive::list_packages(&folder)?),
        Request::PreparePackage { folder, session } => {
            json!(archive::prepare_package(&folder, session)?)
        }
        Request::MoveSession {
            folder,
            session,
            to_bin,
        } => {
            archive::move_session(&folder, session, to_bin)?;
            json!(true)
        }
        Request::AppendLine {
            folder,
            session,
            line,
        } => {
            archive::append_line(&folder, session, &line)?;
            json!(true)
        }
    };
    Ok(value)
}

fn c_string(value: String) -> *mut c_char {
    match CString::new(value.replace('\0', "\u{FFFD}")) {
        Ok(text) => text.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn call_notes_storage_request(data: *const u8, length: usize) -> *mut c_char {
    let response = std::panic::catch_unwind(|| -> StorageResult<Value> {
        if data.is_null() || length > isize::MAX as usize {
            return Err(invalid("Invalid storage request."));
        }
        let bytes = unsafe { slice::from_raw_parts(data, length) };
        dispatch(serde_json::from_slice(bytes)?)
    });
    let body = match response {
        Ok(Ok(value)) => json!({ "value": value }),
        Ok(Err(error)) => json!({ "error": error.to_string() }),
        Err(_) => {
            json!({ "error": "The transcript storage backend could not complete the request." })
        }
    };
    c_string(body.to_string())
}

#[no_mangle]
pub unsafe extern "C" fn call_notes_storage_append(
    path: *const c_char,
    data: *const u8,
    length: usize,
    journal: bool,
) -> *mut c_char {
    let response = std::panic::catch_unwind(|| -> StorageResult<()> {
        if path.is_null() || (data.is_null() && length != 0) || length > isize::MAX as usize {
            return Err(invalid("Invalid transcript append request."));
        }
        let filename = unsafe { CStr::from_ptr(path) }.to_str()?;
        let bytes = if length == 0 {
            &[]
        } else {
            unsafe { slice::from_raw_parts(data, length) }
        };
        archive::append(Path::new(filename), bytes, journal)
    });
    match response {
        Ok(Ok(())) => std::ptr::null_mut(),
        Ok(Err(error)) => c_string(error.to_string()),
        Err(_) => c_string("The transcript storage backend could not append to the file.".into()),
    }
}

#[no_mangle]
pub unsafe extern "C" fn call_notes_storage_free(value: *mut c_char) {
    if !value.is_null() {
        drop(unsafe { CString::from_raw(value) });
    }
}

#[no_mangle]
pub unsafe extern "C" fn call_notes_reference_index(
    data: *const u8,
    length: usize,
) -> *mut references::Library {
    if data.is_null() || length > isize::MAX as usize {
        return std::ptr::null_mut();
    }
    let input = unsafe { slice::from_raw_parts(data, length) };
    std::panic::catch_unwind(|| {
        serde_json::from_slice(input)
            .map(|documents| Box::into_raw(Box::new(references::Library::new(documents))))
            .unwrap_or(std::ptr::null_mut())
    })
    .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "C" fn call_notes_reference_matches(
    index: *const references::Library,
    text: *const c_char,
) -> *mut c_char {
    if index.is_null() || text.is_null() {
        return std::ptr::null_mut();
    }
    std::panic::catch_unwind(|| {
        let index = unsafe { &*index };
        let text = unsafe { CStr::from_ptr(text) }.to_string_lossy();
        c_string(serde_json::to_string(&index.matches(&text)).unwrap_or_else(|_| "[]".into()))
    })
    .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "C" fn call_notes_reference_index_free(index: *mut references::Library) {
    if !index.is_null() {
        drop(unsafe { Box::from_raw(index) });
    }
}
