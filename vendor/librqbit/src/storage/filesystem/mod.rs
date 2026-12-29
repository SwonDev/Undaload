mod fd_pool;
mod fs;
mod opened_file;
mod sparse;

pub use fd_pool::close_idle_files;
pub use fs::{FilesystemStorage, FilesystemStorageFactory};
pub(crate) use opened_file::OpenedFile;
pub use opened_file::OurFileExt;
#[cfg(windows)]
pub use sparse::mark_file_sparse;
