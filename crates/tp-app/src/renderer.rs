//! Renderer okna: wgpu na DirectX 12 (§13, uwaga 8), z zapasem glow (OpenGL) w `main.rs`,
//! gdy DirectX 12 nie da się uruchomić.
//!
//! Próba wgpu (PROGRESS.md, „Notatki Fazy 9 – próba wgpu”): bez blokad wątku UI przy
//! maksymalizacji i zmianie rozmiaru okna (glow na sterowniku Intel Arc: do ok. 2 s),
//! odświeżanie zgodne z ekranem (vsync) i mniej CPU w trakcie odtwarzania.

use eframe::egui_wgpu::{WgpuConfiguration, WgpuSetup, WgpuSetupCreateNew};
use eframe::wgpu;

/// Pojemność stosu deskryptorów widoków (CBV/SRV/UAV) w DirectX 12. wgpu domyślnie rezerwuje
/// 1 mln (ok. 57 MB pamięci procesu na karcie zintegrowanej); egui używa kilkudziesięciu
/// tekstur (czcionki, ikony), więc 64 Ki to duży zapas.
pub const MAX_VIEWS: u32 = 65_536;

/// Ustawienia wgpu dla eframe:
/// - tylko backend DirectX 12 (bez Vulkan/GLES – nie są też wkompilowane);
/// - shadery kompiluje FXC (`d3dcompiler_47.dll` z System32). Domyślny wybór (`Auto`)
///   szukałby najpierw DXC (`dxcompiler.dll`), którego nie ma w System32, a biblioteki
///   spoza System32 są zablokowane (`harden_dll_search`, PLAN.md §4.1);
/// - bez zmiennych środowiskowych `WGPU_*` (inny backend, kompilator, warstwy
///   diagnostyczne albo Agility SDK z dowolnego katalogu);
/// - karta oszczędna (zintegrowana), jeśli jest wybór: program rysuje mało;
/// - mało pamięci: małe bloki (8–64 MiB zamiast 128–256 MiB) i [`MAX_VIEWS`]; na karcie
///   zintegrowanej pamięć GPU to zwykła pamięć RAM procesu (budżet PLAN.md §3.5).
pub fn wgpu_options() -> WgpuConfiguration {
    let mut setup = WgpuSetupCreateNew::without_display_handle();
    setup.instance_descriptor = instance_descriptor();
    setup.power_preference = wgpu::PowerPreference::LowPower;
    let device = std::sync::Arc::clone(&setup.device_descriptor);
    setup.device_descriptor = std::sync::Arc::new(move |adapter| {
        let base = device(adapter);
        wgpu::DeviceDescriptor {
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            required_limits: wgpu::Limits {
                max_non_sampler_bindings: MAX_VIEWS,
                ..base.required_limits.clone()
            },
            ..base
        }
    });
    WgpuConfiguration {
        wgpu_setup: WgpuSetup::CreateNew(setup),
        ..Default::default()
    }
}

/// Instancja wgpu: DirectX 12, FXC, flagi tylko z typu builda (bez zmiennych środowiskowych).
pub fn instance_descriptor() -> wgpu::InstanceDescriptor {
    wgpu::InstanceDescriptor {
        backends: wgpu::Backends::DX12,
        flags: wgpu::InstanceFlags::from_build_config(),
        memory_budget_thresholds: wgpu::MemoryBudgetThresholds::default(),
        backend_options: wgpu::BackendOptions {
            dx12: wgpu::Dx12BackendOptions {
                shader_compiler: wgpu::Dx12Compiler::Fxc,
                ..Default::default()
            },
            ..Default::default()
        },
        display: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ustawienia nie zależą od zmiennych `WGPU_*` i nie dopuszczają DXC ani innych backendów.
    #[test]
    fn tylko_dx12_i_fxc() {
        let d = instance_descriptor();
        assert_eq!(d.backends, wgpu::Backends::DX12);
        assert!(matches!(
            d.backend_options.dx12.shader_compiler,
            wgpu::Dx12Compiler::Fxc
        ));
        assert!(d.backend_options.dx12.agility_sdk.is_none());
        let WgpuSetup::CreateNew(setup) = wgpu_options().wgpu_setup else {
            panic!("oczekiwane CreateNew");
        };
        assert_eq!(setup.instance_descriptor.backends, wgpu::Backends::DX12);
        assert_eq!(setup.power_preference, wgpu::PowerPreference::LowPower);
    }
}
