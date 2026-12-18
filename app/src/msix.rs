use std::{fs, io, os::windows::fs::MetadataExt, path::Path};
use windows_sys::Win32::{
    Foundation::{APPMODEL_ERROR_NO_PACKAGE, ERROR_INSUFFICIENT_BUFFER},
    Storage::{
        FileSystem::FILE_ATTRIBUTE_REPARSE_POINT,
        Packaging::Appx::{GetCurrentPackageFullName, GetStagedPackageOrigin, PackageOrigin_Store},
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

fn package_name_length() -> io::Result<Option<u32>> {
    let mut length = 0;
    match unsafe { GetCurrentPackageFullName(&mut length, std::ptr::null_mut()) } {
        APPMODEL_ERROR_NO_PACKAGE => Ok(None),
        ERROR_INSUFFICIENT_BUFFER => Ok(Some(length)),
        code => Err(io::Error::from_raw_os_error(code as i32)),
    }
}

pub(crate) fn has_identity() -> io::Result<bool> {
    Ok(package_name_length()?.is_some())
}

/// The marker and even the package identity can be shared by sideloaded builds.
pub(crate) fn from_store() -> io::Result<bool> {
    let Some(mut length) = package_name_length()? else {
        return Ok(false);
    };
    let mut name = vec![0u16; length as usize];
    let code = unsafe { GetCurrentPackageFullName(&mut length, name.as_mut_ptr()) };
    if code != 0 {
        return Err(io::Error::from_raw_os_error(code as i32));
    }
    let mut origin = 0;
    let code = unsafe { GetStagedPackageOrigin(name.as_ptr(), &mut origin) };
    if code != 0 {
        return Err(io::Error::from_raw_os_error(code as i32));
    }
    Ok(origin == PackageOrigin_Store)
}
