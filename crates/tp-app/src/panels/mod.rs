//! Panele plików i playlist oraz menu kontekstowe (Faza 3, zadanie 4).
//!
//! - [`files`]: lewy panel „Wczytane pliki” – logika listy (sąsiedzi, kolejność, stan menu),
//! - [`playlists`]: prawy panel „Playlisty” – logika (kolejność, nazwy eksportu),
//! - [`detail_lists`]: panel „Zapisane fragmenty” (listy części linii szczegółowej),
//! - [`view`]: widgety egui i okna dialogowe; zwracają zdarzenia, niczego nie zapisują.

pub mod detail_lists;
pub mod files;
pub mod ops;
pub mod playlists;
pub mod view;

pub use detail_lists::{DetailListRow, DetailListsEvent, DetailListsPanel};
pub use files::{DetailUsage, FileRow, RemovalCheck, RemovalWarnings};
pub use view::{
    show_dialog, Dialog, DialogResult, FilesEvent, FilesPanel, PlaylistsEvent, PlaylistsPanel,
    PromptKind, SendTarget,
};
