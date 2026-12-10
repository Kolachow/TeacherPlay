//! Renderer okna: wgpu na DirectX 12 (§13, uwaga 8), z zapasem glow (OpenGL) w `main.rs`,
//! gdy DirectX 12 nie da się uruchomić na karcie.
//!
//! Próba wgpu (PROGRESS.md, „Notatki Fazy 9 – próba wgpu”): bez blokad wątku UI przy
//! maksymalizacji i zmianie rozmiaru okna (glow na sterowniku Intel Arc: do ok. 2 s),
//! odświeżanie zgodne z ekranem (vsync) i mniej CPU w trakcie odtwarzania.
//!
//! Kolejność prób ([`ATTEMPTS`], W1 z `docs/review-faza9b.md`): DirectX 12 tylko na karcie
//! sprzętowej, potem glow (OpenGL na karcie), a DirectX 12 na procesorze (WARP, „Microsoft
//! Basic Render Driver”) dopiero na końcu – np. maszyna wirtualna bez GPU, gdzie glow nie
//! ruszy. Bez własnego wyboru karty wgpu brało WARP po cichu, gdy karta nie ma sterownika
//! DirectX 12 (np. Intel HD 3000/4000), i program rysował każdą klatkę procesorem zamiast
//! przez OpenGL na karcie.

use std::sync::Arc;

use eframe::egui_wgpu::{WgpuConfiguration, WgpuSetup, WgpuSetupCreateNew};
use eframe::wgpu;

/// Pojemność stosu deskryptorów widoków (CBV/SRV/UAV) w DirectX 12. wgpu domyślnie rezerwuje
/// 1 mln (ok. 57 MB pamięci procesu na karcie zintegrowanej); egui używa kilkudziesięciu
/// tekstur (czcionki, ikony), więc 64 Ki to duży zapas.
pub const MAX_VIEWS: u32 = 65_536;

/// Identyfikator WARP (renderer DirectX 12 na procesorze): dostawca Microsoft, urządzenie 0x8C.
const WARP_VENDOR: u32 = 0x1414;
const WARP_DEVICE: u32 = 0x008C;

/// Jedna próba uruchomienia okna.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attempt {
    /// wgpu, DirectX 12 na karcie sprzętowej (zintegrowanej albo osobnej).
    Dx12Hardware,
    /// glow (OpenGL) – zapas, gdy karta nie ma DirectX 12.
    Glow,
    /// wgpu, DirectX 12 na procesorze (WARP) – ostatnia próba.
    Dx12Software,
}

/// Próby w kolejności.
pub const ATTEMPTS: [Attempt; 3] = [Attempt::Dx12Hardware, Attempt::Glow, Attempt::Dx12Software];

impl Attempt {
    /// Renderer eframe tej próby.
    pub fn renderer(self) -> eframe::Renderer {
        match self {
            Self::Glow => eframe::Renderer::Glow,
            Self::Dx12Hardware | Self::Dx12Software => eframe::Renderer::Wgpu,
        }
    }

    /// Nazwa do `logs\app.log`.
    pub fn label(self) -> &'static str {
        match self {
            Self::Dx12Hardware => "wgpu DX12 (hardware)",
            Self::Glow => "glow (OpenGL)",
            Self::Dx12Software => "wgpu DX12 (software WARP)",
        }
    }

    /// Które karty wolno wybrać (`None` – glow, bez wyboru karty wgpu).
    pub fn policy(self) -> Option<AdapterPolicy> {
        match self {
            Self::Dx12Hardware => Some(AdapterPolicy::Hardware),
            Self::Glow => None,
            Self::Dx12Software => Some(AdapterPolicy::Software),
        }
    }
}

/// Rodzaj kart dopuszczonych w próbie wgpu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdapterPolicy {
    /// Tylko karty sprzętowe; renderer programowy (WARP) odrzucony.
    Hardware,
    /// Tylko renderer programowy (WARP).
    Software,
}

/// Opis karty do wyboru (bez obiektów wgpu – wybór jest funkcją czystą, [`choose_adapter`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdapterDesc {
    pub name: String,
    pub vendor: u32,
    pub device: u32,
    pub device_type: wgpu::DeviceType,
    /// Karta może rysować w oknie (powierzchnia zgodna; bez powierzchni – tak).
    pub surface_ok: bool,
}

impl AdapterDesc {
    fn of(adapter: &wgpu::Adapter, surface: Option<&wgpu::Surface<'_>>) -> Self {
        let info = adapter.get_info();
        Self {
            name: info.name,
            vendor: info.vendor,
            device: info.device,
            device_type: info.device_type,
            surface_ok: surface.is_none_or(|s| adapter.is_surface_supported(s)),
        }
    }

    /// Renderer programowy (procesor): typ `Cpu` albo identyfikator WARP.
    pub fn is_software(&self) -> bool {
        self.device_type == wgpu::DeviceType::Cpu
            || (self.vendor == WARP_VENDOR && self.device == WARP_DEVICE)
    }

    fn summary(&self) -> String {
        let surface = if self.surface_ok { "" } else { ", no surface" };
        format!("{} [{:?}{surface}]", self.name, self.device_type)
    }
}

/// Wybór karty dla `policy`: tylko karty zgodne z oknem; przy [`AdapterPolicy::Hardware`]
/// kolejność jak `PowerPreference::LowPower` w wgpu (zintegrowana, osobna, inna,
/// wirtualna), bez renderera programowego. `Err` – opis kart do `logs\app.log`; eframe
/// zwraca go jako błąd startu, a `main.rs` przechodzi do następnej próby.
pub fn choose_adapter(adapters: &[AdapterDesc], policy: AdapterPolicy) -> Result<usize, String> {
    let rank = |d: &AdapterDesc| match d.device_type {
        wgpu::DeviceType::IntegratedGpu => 0,
        wgpu::DeviceType::DiscreteGpu => 1,
        wgpu::DeviceType::Other => 2,
        wgpu::DeviceType::VirtualGpu => 3,
        wgpu::DeviceType::Cpu => 4,
    };
    let wanted = |d: &AdapterDesc| match policy {
        AdapterPolicy::Hardware => !d.is_software(),
        AdapterPolicy::Software => d.is_software(),
    };
    adapters
        .iter()
        .enumerate()
        .filter(|(_, d)| d.surface_ok && wanted(d))
        .min_by_key(|(i, d)| (rank(d), *i))
        .map(|(i, _)| i)
        .ok_or_else(|| {
            let kind = match policy {
                AdapterPolicy::Hardware => "hardware",
                AdapterPolicy::Software => "software",
            };
            let found = if adapters.is_empty() {
                "none".to_owned()
            } else {
                adapters
                    .iter()
                    .map(AdapterDesc::summary)
                    .collect::<Vec<_>>()
                    .join("; ")
            };
            format!("no {kind} DX12 adapter (found: {found})")
        })
}

/// Wpis do `logs\app.log` o karcie wgpu, na której rysuje program.
pub fn describe_wgpu(attempt: Attempt, info: &wgpu::AdapterInfo) -> String {
    format!(
        "renderer: {}; adapter: {} ({:?}, vendor 0x{:04X}, device 0x{:04X}, driver {})",
        attempt.label(),
        info.name,
        info.device_type,
        info.vendor,
        info.device,
        info.driver,
    )
}

/// Wpis do `logs\app.log` o sterowniku OpenGL (zapas glow): karta i wersja z kontekstu.
pub fn describe_glow(gl: &eframe::glow::Context) -> String {
    use eframe::glow::{self, HasContext};
    // SAFETY: kontekst OpenGL eframe jest bieżący w wątku UI, w którym działa
    // `CreationContext`; zapytania o ciągi nie zmieniają stanu.
    let (vendor, renderer, version) = unsafe {
        (
            gl.get_parameter_string(glow::VENDOR),
            gl.get_parameter_string(glow::RENDERER),
            gl.get_parameter_string(glow::VERSION),
        )
    };
    format!(
        "renderer: {}; adapter: {renderer} (OpenGL, vendor {vendor}, version {version})",
        Attempt::Glow.label()
    )
}

/// Ustawienia wgpu dla eframe w próbie z `policy`:
/// - tylko backend DirectX 12 (bez Vulkan/GLES – nie są też wkompilowane);
/// - własny wybór karty ([`choose_adapter`]) – wgpu samo wzięłoby WARP, gdy karta nie ma
///   DirectX 12, zamiast oddać start zapasowi glow;
/// - shadery kompiluje FXC (`d3dcompiler_47.dll` z System32). Domyślny wybór (`Auto`)
///   szukałby najpierw DXC (`dxcompiler.dll`), którego nie ma w System32, a biblioteki
///   spoza System32 są zablokowane (`harden_dll_search`, PLAN.md §4.1);
/// - bez zmiennych środowiskowych `WGPU_*` (inny backend, kompilator, warstwy
///   diagnostyczne albo Agility SDK z dowolnego katalogu);
/// - karta oszczędna (zintegrowana), jeśli jest wybór: program rysuje mało;
/// - mało pamięci: małe bloki (8–64 MiB zamiast 128–256 MiB) i [`MAX_VIEWS`]; na karcie
///   zintegrowanej pamięć GPU to zwykła pamięć RAM procesu (budżet PLAN.md §3.5).
pub fn wgpu_options(policy: AdapterPolicy) -> WgpuConfiguration {
    let mut setup = WgpuSetupCreateNew::without_display_handle();
    setup.instance_descriptor = instance_descriptor();
    setup.power_preference = wgpu::PowerPreference::LowPower;
    setup.native_adapter_selector = Some(Arc::new(move |adapters, surface| {
        let descs: Vec<AdapterDesc> = adapters
            .iter()
            .map(|a| AdapterDesc::of(a, surface))
            .collect();
        choose_adapter(&descs, policy).map(|i| adapters[i].clone())
    }));
    let device = Arc::clone(&setup.device_descriptor);
    setup.device_descriptor = Arc::new(move |adapter| {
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

/// Wybór karty z listy prawdziwych kart wgpu (test `dll_hardening`, ten sam co w oknie).
pub fn select(adapters: &[wgpu::Adapter], policy: AdapterPolicy) -> Result<wgpu::Adapter, String> {
    let descs: Vec<AdapterDesc> = adapters.iter().map(|a| AdapterDesc::of(a, None)).collect();
    choose_adapter(&descs, policy).map(|i| adapters[i].clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use wgpu::DeviceType::{Cpu, DiscreteGpu, IntegratedGpu, VirtualGpu};

    fn card(name: &str, device_type: wgpu::DeviceType) -> AdapterDesc {
        AdapterDesc {
            name: name.into(),
            vendor: 0x8086,
            device: 0x0166,
            device_type,
            surface_ok: true,
        }
    }

    fn warp() -> AdapterDesc {
        AdapterDesc {
            name: "Microsoft Basic Render Driver".into(),
            vendor: WARP_VENDOR,
            device: WARP_DEVICE,
            device_type: Cpu,
            surface_ok: true,
        }
    }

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
        let WgpuSetup::CreateNew(setup) = wgpu_options(AdapterPolicy::Hardware).wgpu_setup else {
            panic!("oczekiwane CreateNew");
        };
        assert_eq!(setup.instance_descriptor.backends, wgpu::Backends::DX12);
        assert_eq!(setup.power_preference, wgpu::PowerPreference::LowPower);
        assert!(setup.native_adapter_selector.is_some());
    }

    /// Kolejność prób: karta z DX12, glow, a WARP dopiero na końcu.
    #[test]
    fn kolejnosc_prob() {
        assert_eq!(
            ATTEMPTS,
            [Attempt::Dx12Hardware, Attempt::Glow, Attempt::Dx12Software]
        );
        assert_eq!(
            ATTEMPTS.map(Attempt::renderer),
            [
                eframe::Renderer::Wgpu,
                eframe::Renderer::Glow,
                eframe::Renderer::Wgpu
            ]
        );
        assert_eq!(ATTEMPTS.map(Attempt::policy)[1], None);
    }

    /// Karta bez DX12 (np. Intel HD 4000) nie jest na liście, zostaje sam WARP: próba
    /// sprzętowa kończy się błędem (start przechodzi do glow), a nie wyborem WARP.
    #[test]
    fn sam_warp_to_blad_proby_sprzetowej() {
        let list = [warp()];
        let err = choose_adapter(&list, AdapterPolicy::Hardware).unwrap_err();
        assert!(err.contains("no hardware DX12 adapter"), "{err}");
        assert!(err.contains("Microsoft Basic Render Driver [Cpu]"), "{err}");
        assert_eq!(choose_adapter(&list, AdapterPolicy::Software), Ok(0));
        let err = choose_adapter(&[], AdapterPolicy::Hardware).unwrap_err();
        assert!(err.contains("found: none"), "{err}");
    }

    /// WARP rozpoznany także po identyfikatorze, gdy typ nie jest `Cpu`.
    #[test]
    fn warp_po_identyfikatorze() {
        let mut w = warp();
        w.device_type = wgpu::DeviceType::Other;
        assert!(w.is_software());
        assert!(choose_adapter(&[w], AdapterPolicy::Hardware).is_err());
        assert!(!card("Intel(R) Arc(TM) Graphics", IntegratedGpu).is_software());
    }

    /// Zintegrowana przed osobną (mało rysowania), obie przed wirtualną; WARP nigdy w próbie
    /// sprzętowej, a w programowej tylko on.
    #[test]
    fn wybor_karty_sprzetowej() {
        let list = [
            warp(),
            card("NVIDIA GeForce", DiscreteGpu),
            card("Intel(R) UHD Graphics", IntegratedGpu),
        ];
        assert_eq!(choose_adapter(&list, AdapterPolicy::Hardware), Ok(2));
        assert_eq!(choose_adapter(&list, AdapterPolicy::Software), Ok(0));
        let list = [card("Hyper-V", VirtualGpu), card("NVIDIA", DiscreteGpu)];
        assert_eq!(choose_adapter(&list, AdapterPolicy::Hardware), Ok(1));
        let list = [card("Hyper-V", VirtualGpu), warp()];
        assert_eq!(choose_adapter(&list, AdapterPolicy::Hardware), Ok(0));
    }

    /// Karta, która nie rysuje w tym oknie, odpada (np. osobna karta bez wyjścia na ekran).
    #[test]
    fn karta_bez_powierzchni_odpada() {
        let mut igpu = card("Intel(R) UHD Graphics", IntegratedGpu);
        igpu.surface_ok = false;
        let list = [igpu, card("NVIDIA GeForce", DiscreteGpu)];
        assert_eq!(choose_adapter(&list, AdapterPolicy::Hardware), Ok(1));
        let err = choose_adapter(&list[..1], AdapterPolicy::Hardware).unwrap_err();
        assert!(err.contains("no surface"), "{err}");
    }

    /// Wpis w logu: renderer, nazwa karty i typ.
    #[test]
    fn wpis_o_karcie() {
        let info = wgpu::AdapterInfo {
            name: "Intel(R) Arc(TM) Graphics".into(),
            vendor: 0x8086,
            device: 0x7D55,
            device_type: IntegratedGpu,
            device_pci_bus_id: String::new(),
            driver: "32.0.101.9175".into(),
            driver_info: String::new(),
            backend: wgpu::Backend::Dx12,
            subgroup_min_size: 8,
            subgroup_max_size: 32,
            transient_saves_memory: None,
            limit_bucket: None,
        };
        assert_eq!(
            describe_wgpu(Attempt::Dx12Hardware, &info),
            "renderer: wgpu DX12 (hardware); adapter: Intel(R) Arc(TM) Graphics \
             (IntegratedGpu, vendor 0x8086, device 0x7D55, driver 32.0.101.9175)"
        );
    }
}
