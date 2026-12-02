use std::{fs, io, os::windows::fs::MetadataExt, path::Path};
use windows_sys::Win32::{
    Foundation::{APPMODEL_ERROR_NO_PACKAGE, ERROR_INSUFFICIENT_BUFFER},
    Storage::{
        FileSystem::FILE_ATTRIBUTE_REPARSE_POINT, Packaging::Appx::GetCurrentPackageFullName,
    },
};

pub(crate) fn has_marker(directory: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(directory.join("msix")) {
        Ok(metadata)
            if metadata.is_file()
                && metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0 =>
        {
            Ok(true)
        }
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "The MSIX marker must be a regular file",
        )),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

pub(crate) fn has_identity() -> io::Result<bool> {
    let mut length = 0;
    match unsafe { GetCurrentPackageFullName(&mut length, std::ptr::null_mut()) } {
        APPMODEL_ERROR_NO_PACKAGE => Ok(false),
        ERROR_INSUFFICIENT_BUFFER => Ok(true),
        code => Err(io::Error::from_raw_os_error(code as i32)),
    }
}
