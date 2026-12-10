//! Widma nagrań linii szczegółowej (przebieg pod częściami, podpis „część N”) – pamięć
//! podręczna bez dekodowania, z cache widma na dysku (`Store::peaks_path`).
//!
//! Wpis jest aktualny tak długo, jak plik `.peaks` ma ten sam rozmiar i czas zmiany,
//! a parametry ciszy są te same (D4 z przeglądu Fazy 9):
//! - brak cache widma (np. nagranie z importu `.tpplaylist`, jeszcze nieotwierane) nie jest
//!   zapamiętywany – przy następnym odświeżeniu próba się powtarza (stat pliku), więc po
//!   otwarciu nagrania linia od razu dostaje przebieg i numery części;
//! - nowy albo zmieniony plik `.peaks` (ponowny import, przeliczenie) wczytuje się od nowa;
//! - zmiana progu ciszy liczy podział od nowa z poziomów w pamięci (bez czytania dysku);
//! - pamięć obejmuje tylko nagrania bieżącej linii – reszta jest zwalniana.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::SystemTime;

use tp_audio::PeakCache;
use tp_core::{LevelEnvelope, Schedule, SilenceParams};
use tp_store::{DetailEntry, MediaId, RecordingState, Store};

use crate::waveform::WaveformData;

/// Rozmiar i czas zmiany pliku `.peaks` – zmiana któregoś = wpis nieaktualny.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FileStamp {
    len: u64,
    modified: Option<SystemTime>,
}

impl FileStamp {
    fn of(path: &Path) -> Option<Self> {
        let meta = std::fs::metadata(path).ok()?;
        meta.is_file().then(|| Self {
            len: meta.len(),
            modified: meta.modified().ok(),
        })
    }
}

struct Cached {
    stamp: FileStamp,
    envelope: LevelEnvelope,
    peaks: Arc<PeakCache>,
    params: SilenceParams,
    data: WaveformData,
}

fn waveform(
    peaks: Arc<PeakCache>,
    envelope: &LevelEnvelope,
    params: &SilenceParams,
) -> WaveformData {
    let schedule = Schedule::build(&envelope.detect(params), &[]);
    WaveformData::new(peaks, &schedule)
}

/// Widma nagrań bieżącej linii szczegółowej.
#[derive(Default)]
pub struct LineRecordings {
    cached: HashMap<MediaId, Cached>,
}

impl LineRecordings {
    /// Dopasowuje pamięć do części linii (`entries`): wczytuje brakujące i zmienione widma,
    /// przelicza podział przy innych parametrach ciszy, zwalnia nagrania spoza linii.
    pub fn refresh(&mut self, store: &Store, entries: &[DetailEntry], params: &SilenceParams) {
        let mut wanted: Vec<MediaId> = entries
            .iter()
            .filter(|e| e.state == RecordingState::Ready)
            .filter_map(|e| e.media)
            .collect();
        wanted.sort_by_key(|m| m.0);
        wanted.dedup();
        self.cached
            .retain(|m, _| wanted.binary_search_by_key(&m.0, |w| w.0).is_ok());
        for media in wanted {
            let path = match store.media(media) {
                Ok(Some(rec)) => store.peaks_path(&rec),
                _ => {
                    self.cached.remove(&media);
                    continue;
                }
            };
            let Some(stamp) = FileStamp::of(&path) else {
                self.cached.remove(&media);
                continue;
            };
            if let Some(c) = self.cached.get_mut(&media) {
                if c.stamp == stamp {
                    if c.params != *params {
                        c.data = waveform(c.peaks.clone(), &c.envelope, params);
                        c.params = *params;
                    }
                    continue;
                }
            }
            match PeakCache::load(&path) {
                Ok(peaks) => {
                    let envelope = LevelEnvelope::new(
                        peaks.rms_db(),
                        peaks.window_frames(),
                        peaks.sample_rate(),
                        peaks.total_frames(),
                    );
                    let peaks = Arc::new(peaks);
                    let data = waveform(peaks.clone(), &envelope, params);
                    self.cached.insert(
                        media,
                        Cached {
                            stamp,
                            envelope,
                            peaks,
                            params: *params,
                            data,
                        },
                    );
                }
                // Uszkodzony albo stary format – bez przebiegu; następne odświeżenie spróbuje
                // znowu (cache przelicza otwarcie nagrania).
                Err(_) => {
                    self.cached.remove(&media);
                }
            }
        }
    }

    /// Widmo nagrania (`None` – brak cache widma, pliku albo nagrania spoza linii).
    pub fn get(&self, media: MediaId) -> Option<&WaveformData> {
        self.cached.get(&media).map(|c| &c.data)
    }

    /// Liczba nagrań w pamięci.
    pub fn len(&self) -> usize {
        self.cached.len()
    }

    pub fn is_empty(&self) -> bool {
        self.cached.is_empty()
    }
}
