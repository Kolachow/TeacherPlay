//! Ręczny test zabezpieczenia DLL (Faza 6): po `harden_dll_search()` (biblioteki ładowane
//! w trakcie działania tylko z System32 – tak startuje `teacherplay-app`) działa
//! dekodowanie WMA przez Media Foundation i wyjście dźwięku WASAPI.
//!
//! ```text
//! cargo test -p tp-app --release --test dll_hardening -- --ignored --nocapture
//! ```
//!
//! Testy wgpu (`wgpu_dx12_tylko_z_system32`, Faza 9, i `wgpu_warp_tylko_z_system32`, W1):
//! renderer wgpu na DirectX 12 z ustawieniami i wyborem karty programu – karta sprzętowa
//! albo WARP (ostatnia próba), urządzenie i potok z shaderem (kompilacja FXC) bez żadnej
//! biblioteki spoza System32 i bez `dxcompiler.dll`.
//!
//! Okno OpenGL (glow, zapas) sprawdza się, uruchamiając sam program (PROGRESS.md, Faza 6).

#[cfg(windows)]
#[test]
#[ignore = "wymaga karty dźwiękowej (gra cyfrową ciszę, nic nie słychać)"]
fn dzwiek_i_media_foundation_po_ograniczeniu_dll() {
    use std::path::Path;
    use std::time::{Duration, Instant};
    use tp_audio::engine::{OutputStatus, PlaybackState, Player};
    use tp_audio::MemoryStream;
    use tp_core::schedule::Schedule;

    assert!(tp_launcher::client::harden_dll_search());

    // WMA dekoduje systemowa Media Foundation (mfplat.dll i kodeki ładowane dynamicznie).
    let wma = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("tp-audio")
        .join("tests")
        .join("fixtures")
        .join("tone.wma");
    let audio = tp_audio::decode_all(&wma).expect("dekodowanie WMA przez Media Foundation");
    assert!(audio.frames() > 0);

    // WASAPI (cpal): 3 s ciszy na domyślnym urządzeniu.
    let sr = 44_100u32;
    let frames = u64::from(sr) * 3;
    let silence = MemoryStream::new(vec![0.0f32; frames as usize * 2], sr, 2);
    let mut p = Player::new();
    p.load_stream(Box::new(silence), Schedule::identity(frames, sr), 0);
    p.play();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let s = p.status();
        if s.output == OutputStatus::NoDevice {
            eprintln!("brak urządzenia wyjściowego – pomijam część WASAPI");
            return;
        }
        if s.state == PlaybackState::Playing && s.position > u64::from(sr) / 2 {
            eprintln!("wyjście: {:?}, {:?}", s.output, p.take_events());
            break;
        }
        assert!(Instant::now() < deadline, "odtwarzanie nie ruszyło: {s:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
    p.pause();
}

/// wgpu po `harden_dll_search()` z ustawieniami programu (`tp_app::renderer`): karta
/// sprzętowa wybrana tak jak w oknie (bez WARP), urządzenie DirectX 12, potok renderowania
/// z shaderem WGSL (HLSL kompilowany przez FXC), potem kontrola bibliotek procesu –
/// wszystkie z System32 (sterownik karty z DriverStore też tam leży), `d3dcompiler_47.dll`
/// załadowany, `dxcompiler.dll`/`dxil.dll` nie.
#[cfg(windows)]
#[test]
#[ignore = "wymaga karty z DirectX 12"]
fn wgpu_dx12_tylko_z_system32() {
    let info = wgpu_dx12_check(tp_app::renderer::AdapterPolicy::Hardware);
    assert_ne!(info.device_type, eframe::wgpu::DeviceType::Cpu, "{info:?}");
}

/// Ostatnia próba renderera (W1): DirectX 12 na procesorze (WARP, `d3d10warp.dll`) po
/// `harden_dll_search()` – też tylko z System32 i z FXC.
#[cfg(windows)]
#[test]
#[ignore = "wymaga Windows z WARP (Windows 10/11)"]
fn wgpu_warp_tylko_z_system32() {
    let info = wgpu_dx12_check(tp_app::renderer::AdapterPolicy::Software);
    assert_eq!(info.device_type, eframe::wgpu::DeviceType::Cpu, "{info:?}");
    assert!(
        module_path("d3d10warp.dll").is_some(),
        "WARP nie załadowany"
    );
}

/// Karta wybrana przez program dla `policy`, urządzenie, potok z shaderem i kontrola
/// bibliotek procesu (zob. [`wgpu_dx12_tylko_z_system32`]).
#[cfg(windows)]
fn wgpu_dx12_check(policy: tp_app::renderer::AdapterPolicy) -> eframe::wgpu::AdapterInfo {
    use eframe::wgpu;
    use std::path::{Path, PathBuf};

    assert!(tp_launcher::client::harden_dll_search());
    let instance = wgpu::Instance::new(tp_app::renderer::instance_descriptor());
    let adapters = block_on(instance.enumerate_adapters(wgpu::Backends::DX12));
    for a in &adapters {
        eprintln!("dostępna karta: {:?}", a.get_info());
    }
    let adapter = tp_app::renderer::select(&adapters, policy).expect("karta DirectX 12");
    let info = adapter.get_info();
    eprintln!("wybrana ({policy:?}): {info:?}");
    let (device, _queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        memory_hints: wgpu::MemoryHints::MemoryUsage,
        required_limits: wgpu::Limits {
            max_non_sampler_bindings: tp_app::renderer::MAX_VIEWS,
            ..wgpu::Limits::default()
        },
        ..Default::default()
    }))
    .expect("urządzenie DirectX 12");
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: None,
        source: wgpu::ShaderSource::Wgsl(
            "@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
                 return vec4<f32>(f32(i) - 1.0, 0.0, 0.0, 1.0);
             }
             @fragment fn fs() -> @location(0) vec4<f32> { return vec4<f32>(1.0, 0.0, 0.0, 1.0); }"
                .into(),
        ),
    });
    let _pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: None,
        layout: None,
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::TextureFormat::Bgra8Unorm.into())],
        }),
        multiview_mask: None,
        cache: None,
    });

    let canon = |p: PathBuf| std::fs::canonicalize(&p).unwrap_or(p);
    let system32 = module_path("kernel32.dll")
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .map(canon)
        .expect("katalog System32");
    let fxc = canon(module_path("d3dcompiler_47.dll").expect("FXC nie załadowany"));
    assert_eq!(fxc.parent(), Some(system32.as_path()), "{fxc:?}");
    for dll in ["dxcompiler.dll", "dxil.dll"] {
        assert!(module_path(dll).is_none(), "{dll} załadowany");
    }
    let exe = canon(std::env::current_exe().unwrap());
    for m in loaded_modules().into_iter().map(canon) {
        assert!(
            m.starts_with(&system32) || m == exe,
            "biblioteka spoza System32: {m:?}"
        );
    }
    info
}

/// Prosty `block_on`: futures wgpu na DirectX 12 kończą się od razu.
#[cfg(windows)]
fn block_on<F: std::future::Future>(f: F) -> F::Output {
    let mut f = std::pin::pin!(f);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        if let std::task::Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
        std::thread::yield_now();
    }
}

/// Pełna ścieżka biblioteki już załadowanej w tym procesie (bez ładowania).
#[cfg(windows)]
fn module_path(name: &str) -> Option<std::path::PathBuf> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    let wide: Vec<u16> = std::ffi::OsStr::new(name)
        .encode_wide()
        .chain(Some(0))
        .collect();
    // SAFETY: ciąg zakończony zerem; uchwyt nie zwiększa licznika odwołań.
    let h = unsafe { GetModuleHandleW(wide.as_ptr()) };
    if h.is_null() {
        return None;
    }
    module_file(h)
}

#[cfg(windows)]
fn module_file(h: windows_sys::Win32::Foundation::HMODULE) -> Option<std::path::PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::LibraryLoader::GetModuleFileNameW;
    let mut buf = vec![0u16; 32_768];
    // SAFETY: bufor o podanej długości, uchwyt modułu tego procesu.
    let n = unsafe { GetModuleFileNameW(h, buf.as_mut_ptr(), buf.len() as u32) } as usize;
    (n > 0).then(|| std::ffi::OsString::from_wide(&buf[..n]).into())
}

/// Wszystkie biblioteki załadowane w tym procesie.
#[cfg(windows)]
fn loaded_modules() -> Vec<std::path::PathBuf> {
    use windows_sys::Win32::System::ProcessStatus::EnumProcessModules;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut mods = vec![std::ptr::null_mut(); 4096];
    let mut needed = 0u32;
    // SAFETY: bufor uchwytów o podanym rozmiarze w bajtach, pseudo-uchwyt bieżącego procesu.
    let ok = unsafe {
        EnumProcessModules(
            GetCurrentProcess(),
            mods.as_mut_ptr(),
            std::mem::size_of_val(mods.as_slice()) as u32,
            &mut needed,
        )
    };
    assert!(ok != 0, "EnumProcessModules");
    let count = (needed as usize / std::mem::size_of::<usize>()).min(mods.len());
    mods[..count]
        .iter()
        .filter_map(|&h| module_file(h))
        .collect()
}
