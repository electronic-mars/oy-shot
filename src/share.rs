//! Windows' own "Share" window: mail, nearby computers, installed programs.
use std::cell::Cell;

use windows::ApplicationModel::DataTransfer::*;
use windows::Foundation::Collections::IIterable;
use windows::Foundation::TypedEventHandler;
use windows::Storage::Streams::RandomAccessStreamReference;
use windows::Storage::{IStorageItem, StorageFile, StorageFolder};
use windows::Win32::UI::Shell::IDataTransferManagerInterop;
use windows::core::*;

use crate::lang::t;
use crate::output::{Pic, free_name};
use crate::{app, toast};

thread_local!(static ASKED: Cell<Option<i64>> = const { Cell::new(None) });

pub fn show(pic: Pic) {
    if let Err(e) = open(&pic) {
        toast::fail(t("Не вдалося поділитися", "Could not share"), &e.message());
    }
}

fn open(pic: &Pic) -> Result<()> {
    let dir = std::env::temp_dir().join("OYShot");
    _ = std::fs::remove_dir_all(&dir); // the pictures shared before
    let path = free_name(&dir, false);
    std::fs::create_dir_all(&dir).and_then(|_| pic.write(&path)).map_err(|e| Error::new(windows::Win32::Foundation::E_FAIL, e.to_string()))?;
    // the picture is alone in its folder: Windows makes the list of files itself
    let folder = StorageFolder::GetFolderFromPathAsync(&HSTRING::from(dir.as_os_str()))?.join()?;
    let items = AgileReference::new(&folder.GetItemsAsyncOverloadDefaultStartAndCount()?.join()?)?;
    let file = AgileReference::new(&StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))?.join()?)?;
    let h = app().main;
    let interop = factory::<DataTransferManager, IDataTransferManagerInterop>()?;
    let manager: DataTransferManager = unsafe { interop.GetForWindow(h)? };
    if let Some(old) = ASKED.take() {
        manager.RemoveDataRequested(old)?; // the picture shared before
    }
    let asked = manager.DataRequested(&TypedEventHandler::<DataTransferManager, DataRequestedEventArgs>::new(move |_, args| {
        let data = args.ok()?.Request()?.Data()?;
        data.Properties()?.SetTitle(&HSTRING::from(t("Знімок екрана", "Screenshot")))?;
        data.SetStorageItemsReadOnly(&items.resolve()?.cast::<IIterable<IStorageItem>>()?)?;
        data.SetBitmap(&RandomAccessStreamReference::CreateFromFile(&file.resolve()?)?)
    }))?;
    ASKED.set(Some(asked));
    unsafe { interop.ShowShareUIForWindow(h) }
}
