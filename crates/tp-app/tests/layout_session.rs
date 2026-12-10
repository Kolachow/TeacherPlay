//! Wybór układu zapisuje się w `session_state.ui.layout` i wraca po ponownym otwarciu bazy
//! (katalog tymczasowy, bez `%APPDATA%`). Przełączenie nie zmienia pozostałych sekcji sesji.

use tp_app::layouts::LayoutKind;
use tp_store::{DataDir, SessionState, Store};

#[test]
fn uklad_wraca_po_restarcie_razem_z_reszta_sesji() {
    let tmp = tempfile::tempdir().unwrap();
    for kind in LayoutKind::ALL {
        let mut state = SessionState::default();
        state.playback.tempo = 0.75;
        state.ui.layout = Some(kind.id().to_owned());
        {
            let mut store = Store::open(DataDir::new(tmp.path())).unwrap();
            store.save_session(&state).unwrap();
        }
        let store = Store::open(DataDir::new(tmp.path())).unwrap();
        let restored = store.load_session().unwrap().state;
        assert_eq!(
            LayoutKind::from_session(restored.ui.layout.as_deref()),
            kind
        );
        assert_eq!(restored.playback.tempo, 0.75);
    }
}

#[test]
fn nieznany_uklad_w_sesji_daje_klasyczny() {
    let tmp = tempfile::tempdir().unwrap();
    let mut state = SessionState::default();
    state.ui.layout = Some("kafelki".into());
    let mut store = Store::open(DataDir::new(tmp.path())).unwrap();
    store.save_session(&state).unwrap();
    let restored = store.load_session().unwrap().state;
    assert_eq!(
        LayoutKind::from_session(restored.ui.layout.as_deref()),
        LayoutKind::Classic
    );
}
