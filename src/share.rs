//! Windows' own "Share" window: mail, nearby computers, installed programs. It opens only over a
//! window that is seen, so the picture stays where it was taken until the sharing is over.
use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use windows::ApplicationModel::DataTransfer::*;
use windows::Foundation::Collections::IIterable;
use windows::Foundation::TypedEventHandler;
use windows::Storage::Streams::RandomAccessStreamReference;
use windows::Storage::{IStorageItem, StorageFile, StorageFolder};
use windows::Win32::Foundation::*;
use windows::Win32::UI::Shell::IDataTransferManagerInterop;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

use crate::lang::t;
use crate::output::{Pic, copy_picture, free_name};
use crate::{app, pin, toast, win};

/// What is being shared, until Windows takes it.
struct Offer {
    h: HWND,
    pic: Pic,
    taken: Arc<AtomicBool>,
}

thread_local!(static OFFER: RefCell<Option<Offer>> = const { RefCell::new(None) });

pub fn show(pic: Pic, x: i32, y: i32) {
    let h = pin::lay(pic.clone(), x, y, WINDOW_EX_STYLE(0));
    win::front(h);
    let taken = Arc::new(AtomicBool::new(false));
    let done = open(h, &pic, taken.clone());
    OFFER.set(Some(Offer { h, pic, taken }));
    match done {
        Ok(()) => unsafe { _ = SetTimer(Some(app().main), crate::T_SHARE, 4000, None) },
        Err(e) => refused(&e.message()),
    }
}

/// Windows has had its time to open the window.
pub fn look() {
    if OFFER.with_borrow(|o| o.as_ref().is_some_and(|o| !o.taken.load(Relaxed))) {
        refused(t("Windows не відкрила своє вікно", "Windows did not open its window"));
    }
    OFFER.take();
}

/// The picture is not lost: it goes to the clipboard.
fn refused(why: &str) {
    let Some(o) = OFFER.take() else { return };
    unsafe { _ = PostMessageW(Some(o.h), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    let title = t("Не вдалося поділитися", "Could not share");
    match copy_picture(app().main, &o.pic) {
        Ok(()) => toast::fail(title, &format!("{why}. {}", t("Знімок у буфері обміну.", "The picture is in the clipboard."))),
        Err(_) => toast::fail(title, why),
    }
}

fn open(h: HWND, pic: &Pic, taken: Arc<AtomicBool>) -> Result<()> {
    let dir = std::env::temp_dir().join("OYShot");
    _ = std::fs::remove_dir_all(&dir); // the pictures shared before
    let path = free_name(&dir, false);
    std::fs::create_dir_all(&dir).and_then(|_| pic.write(&path)).map_err(|e| Error::new(E_FAIL, e.to_string()))?;
    // the picture is alone in its folder: Windows makes the list of files itself
    let folder = StorageFolder::GetFolderFromPathAsync(&HSTRING::from(dir.as_os_str()))?.join()?;
    let items = AgileReference::new(&folder.GetItemsAsyncOverloadDefaultStartAndCount()?.join()?)?;
    let file = AgileReference::new(&StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))?.join()?)?;
    let interop = factory::<DataTransferManager, IDataTransferManagerInterop>()?;
    let manager: DataTransferManager = unsafe { interop.GetForWindow(h)? };
    let window = h.0 as isize;
    let over = move || unsafe { _ = PostMessageW(Some(HWND(window as _)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    manager.DataRequested(&TypedEventHandler::<DataTransferManager, DataRequestedEventArgs>::new(move |_, args| {
        taken.store(true, Relaxed);
        let data = args.ok()?.Request()?.Data()?;
        data.Properties()?.SetTitle(&HSTRING::from(t("Знімок екрана", "Screenshot")))?;
        data.SetStorageItemsReadOnly(&items.resolve()?.cast::<IIterable<IStorageItem>>()?)?;
        data.SetBitmap(&RandomAccessStreamReference::CreateFromFile(&file.resolve()?)?)?;
        // told only by Windows that knows how; else the picture is closed by hand
        _ = data.ShareCompleted(&TypedEventHandler::new(move |_, _| Ok(over())));
        _ = data.ShareCanceled(&TypedEventHandler::new(move |_, _| Ok(over())));
        Ok(())
    }))?;
    unsafe { interop.ShowShareUIForWindow(h) }
}
