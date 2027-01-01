//! Process-wide UI language, including messages produced by background workers.
use std::fmt::Display;
use std::sync::atomic::{AtomicBool, Ordering};
static KOREAN: AtomicBool = AtomicBool::new(true);
pub fn ko() -> bool {
    KOREAN.load(Ordering::Relaxed)
}
pub fn set(l: crate::language::Language) {
    KOREAN.store(l.korean(), Ordering::Relaxed)
}
// Each entry emits one accessor. Rust validates both format strings against
// the same parameters. Also keep the literal pairs for cached static notices.
macro_rules! messages {
    ($( $key:ident $( ($($arg:ident:$ty:ty),*) [$($fmt:tt)*] )? => $kr:literal, $en:literal; )*) => {
        $(messages!(@def $key $( ($($arg:$ty),*) [$($fmt)*] )? => $kr,$en);)*
        pub(super) const PAIRS: &[(&str,&str)] = &[$(($kr,$en),)*];
    };
    (@def $key:ident => $kr:literal,$en:literal) => {
        pub fn $key() -> &'static str { if ko() { $kr } else { $en } }
    };
    (@def $key:ident ($($arg:ident:$ty:ty),*) [$($fmt:tt)*] => $kr:literal,$en:literal) => {
        pub fn $key($($arg:$ty),*) -> String {
            if ko() { format!($kr,$($fmt)*) } else { format!($en,$($fmt)*) }
        }
    };
}

pub fn cached(message: &str) -> &str {
    for &(kr, en) in PAIRS {
        if message == kr || message == en {
            return if ko() { kr } else { en };
        }
    }
    message
}

// Keep arguments until Display is called, even when an update outlives a UI switch.
#[derive(Debug)]
pub(crate) enum UpdateDetail {
    Package(String),
    Http(u16),
}
impl Display for UpdateDetail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&match self {
            Self::Package(version) => no_update_package_yet_for(version),
            Self::Http(code) => http_check_repository_and_access(code),
        })
    }
}
impl std::error::Error for UpdateDetail {}
#[test]
fn complete() {
    for &(k, e) in PAIRS.iter().chain(fixtures::PAIRS) {
        assert!(
            !k.trim().is_empty()
                && !e.trim().is_empty()
                && !e.contains(['—', '\''])
                && !e.chars().any(|c| ('가'..='힣').contains(&c)),
            "{e}"
        );
    }
}
messages! {
 mt_timeout => "번역 시간이 초과되었습니다", "Translation timed out";
 mt_exit => "번역기가 종료되었습니다", "The translator stopped";
 mt_blocked => "Windows가 번역기 실행을 차단했습니다. 스마트 앱 컨트롤을 확인하세요", "Windows blocked the translator. Check Smart App Control";
 mt_title => "번역", "Translation";
 mt_listen(lang:&str,s:f64)[lang,s] => "{}로 번역 · 듣는 중 {:.1}s", "Translate to {} · Listening {:.1}s";
 mt_busy(lang:&str)[lang] => "{}로 번역하는 중…", "Translating to {}…";
 mt_done(lang:&str,s:&str)[lang,s] => "{}로 번역했습니다 · {}", "Translated to {} · {}";
 mt_failed => "번역하지 못했습니다. 원문을 복사했으니 Ctrl+V 로 넣으세요", "Translation failed. Press Ctrl+V to paste the original";
 mt_skip => "번역할 언어가 받아쓰기 언어와 같습니다. 받아쓴 그대로 넣었습니다", "The two languages are the same. Original inserted";
 mt_intro => "번역 키를 누른 채 말하고 떼면 번역한 글이 들어갑니다. 틀릴 수 있으니 중요한 글은 확인하세요.", "Hold the translation key and speak. Release to insert the translation. Check important messages.";
 mt_to => "번역할 언어", "Translate to";
 mt_hint => "받아쓰기 언어와 같으면 바로 전에 쓰던 받아쓰기 언어로 옮깁니다.", "If the languages match, your previous dictation language is used.";
 mt_key => "번역 키", "Translation key";
 mt_off => "쓰지 않음", "Off";
 mt_model => "번역 모델", "Translation model";
 mt_missing => "받지 않음", "Not downloaded";
 mt_verify => "아직 다 준비되지 않았습니다. 받기를 누르면 이어서 합니다", "Not finished. Click Download to continue";
 mt_off_warning => "번역 모델을 확인하지 못해 번역 키를 껐습니다. 설정의 번역 탭에서 받기를 누르세요", "The translation model could not be verified, so the translation key is off. Click Download in the Translation tab";
 mt_progress(n:u64)[n] => "받는 중 {}%", "Downloading {}%";
 mt_check => "확인하는 중", "Checking";
 mt_ready => "준비됨", "Ready";
 mt_on_gpu => "준비됨 · GPU", "Ready · GPU";
 mt_on_cpu => "준비됨 · CPU", "Ready · CPU";
 mt_low_memory => "준비됨 · CPU (GPU 메모리가 부족했습니다)", "Ready · CPU (not enough free GPU memory)";
 mt_download(n:&str)[n] => "받기 (약 {} MB)", "Download ({} MB)";
 mt_cancel => "취소", "Cancel";
 mt_delete => "삭제", "Delete";
 mt_memory => "번역도 이 PC 안에서만 합니다. 번역할 때만 메모리를 1.7 GB 쯤 더 쓰고, 10분 동안 쓰지 않으면 비웁니다.", "Translation stays on this PC. It uses about 1.7 GB of extra memory, freed after 10 idle minutes.";
 mt_terms => "번역 용어집", "Glossary";
 mt_open => "용어집 열기", "Open glossary";
 mt_sample => "꼭 그렇게 옮겨야 하는 말을 적습니다. 예: 풀 리퀘스트 => pull request", "Specify preferred translations, one pair per line. Use => between the two terms.";
 mt_arm => "ARM PC 에서는 아직 쓸 수 없습니다", "Not available on ARM PCs yet";
 mt_test => "번역 시험에 실패했습니다", "Translation test failed";
    dictation_language => "받아쓰기 언어", "Dictation language";
    switch_label => "언어 바꾸기", "Switch language";
    switch_note => "최근에 쓴 두 언어를 오갑니다.", "Switches between your last two languages.";
    no_history => "다른 언어를 먼저 한 번 골라 주세요", "Choose another language first";
    recent => "최근 받아쓴 글 복사", "Copy recent dictation";
    recent_copied => "복사했습니다. Ctrl+V 로 넣으세요", "Copied. Press Ctrl+V to paste";
    recent_failed => "복사하지 못했습니다. 다시 골라 주세요", "Copy failed. Try again";
    tiny_language => "초경량은 한국어만 지원합니다", "Tiny supports Korean only";
    wait_language => "모델 준비가 끝나면 바꿔 주세요", "Wait for the model to be ready";
    restart_language => "다시 시작한 뒤 바꿔 주세요", "Wait for restart";

    duplicate_training_language => "학습 언어가 두 번 이상 적혀 있습니다.", "Duplicate training language";
    unknown_training_language => "알 수 없는 학습 언어입니다.", "Unknown training language";
    speech_test_failed_cer_check_model(rate:impl Display) [rate=rate] => "음성 인식 자체 시험에서 결과가 틀렸습니다 (CER {rate:.4}). 모델과 장치 호환성을 확인하세요.", "Speech test failed (CER {rate:.4}). Check model and device compatibility.";
    no_model_ids_available => "모델 ID 부족", "No model IDs available";
    my_model => "내 모델", "My model";
    name_already_in_use => "이름 중복", "Name already in use";
    apply_another_model_before_removing_this => "사용 중인 모델입니다. 먼저 다른 모델을 적용하세요.", "Apply another model before removing this one.";
    cannot_save_migration_history => "이전 기록을 저장할 수 없습니다", "Cannot save migration history";
    cannot_verify_source_txt => "SOURCE.txt 확인 실패", "Cannot verify SOURCE.txt";
    cannot_migrate(pack:impl Display) [pack=pack] => "{pack} 팩 이전 실패", "Cannot migrate {pack}";
    cannot_read_source_txt_for(pack:impl Display) [pack=pack] => "{pack} SOURCE.txt 읽기 실패", "Cannot read SOURCE.txt for {pack}";
    cannot_save_custom_model_selection => "선택한 개인 모델 설정을 저장할 수 없습니다", "Cannot save custom model selection";
    cannot_migrate_custom_model(e:impl Display) [e=e] => "개인 모델 이전 실패: {e:#}", "Cannot migrate custom model: {e:#}";
    cannot_register_existing_model => "기존 모델 등록 실패", "Cannot register existing model";
    cannot_register_pending_model => "대기 중인 모델 등록 실패", "Cannot register pending model";
    no_compatible_cuda_pack_check_device => "--device cuda에 맞는 내 모델 GPU 팩이 없거나 CUDA를 지원하지 않습니다. 바로 가기나 자동 실행의 --device 설정을 확인하거나 다른 모델을 선택하세요.", "No compatible pack for --device cuda. Check --device or select another model.";
    no_cpu_pack_check_device_or => "--device cpu에 맞는 내 모델 CPU 팩이 없습니다. 바로 가기나 자동 실행의 --device 설정을 확인하거나 다른 모델을 선택하세요.", "No pack for --device cpu. Check --device or select another model.";
    no_usable_custom_pack_select_another => "사용할 수 있는 내 모델 팩이 없습니다. 다른 모델을 선택하세요.", "No usable custom pack. Select another model.";
    off => "끔", "Off";
    right_ctrl => "오른쪽 Ctrl", "Right Ctrl";
    right_alt => "오른쪽 Alt", "Right Alt";
    left_shift => "왼쪽 Shift", "Left Shift";
    left_ctrl => "왼쪽 Ctrl", "Left Ctrl";
    left_alt => "왼쪽 Alt", "Left Alt";
    left_win => "왼쪽 Win", "Left Win";
    right_win => "오른쪽 Win", "Right Win";
    menu => "메뉴 키", "Menu";
    right_shift => "오른쪽 Shift", "Right Shift";
    hangul => "한/영", "Hangul";
    hanja => "한자", "Hanja";
    hex_key(k:u8) [k=k] => "키 0x{k:02X}", "Key 0x{k:02X}";
    cohere_standard => "Cohere 표준", "Cohere Standard";
    cohere_light_cpu_only => "Cohere 경량 · CPU 전용", "Cohere Light · CPU only";
    tiny_moonshine_tiny_ko_cpu_only => "초경량(Moonshine tiny-ko) · CPU 전용", "Tiny (Moonshine tiny-ko) · CPU only";
    use_autostart_alone => "--autostart는 단독으로 사용하세요", "Use --autostart alone";
    use_console_or_list_devices_separately => "--console과 --list-devices는 함께 사용할 수 없습니다", "Use --console or --list-devices separately";
    show_settings_requires_the_gui => "--show-settings는 GUI 실행 전용입니다", "--show-settings requires the GUI";
    cannot_open_microphone(e:impl Display) [e=e] => "마이크를 못 열어요: {e}", "Cannot open microphone: {e}";
    error_panic_resetting_audio => "error: panic, 녹음 초기화", "error: panic, resetting audio";
    cannot_save_settings(e:impl Display) [e=e] => "설정 저장 실패: {e}", "Cannot save settings: {e}";
    cannot_stop_microphone(e:impl Display) [e=e] => "마이크 중지 오류: {e}", "Cannot stop microphone: {e}";
    using_cpu_run_soritype_once_without => "GPU 라이브러리가 없어 CPU 로 실행합니다. soritype 을 인자 없이 한 번 실행하면 GPU 를 준비합니다", "Using CPU. Run soritype once without arguments to prepare the GPU.";
    run_soritype_without_arguments_to_prepare => "GPU 라이브러리가 없습니다. soritype을 인자 없이 한 번 실행해 GPU를 준비하거나 --runtime으로 GPU DLL 폴더를 지정하세요. CPU 모델이면 --device cpu로 실행하세요.", "Run soritype without arguments to prepare GPU libraries, set --runtime to the GPU DLL folder or use --device cpu.";
    directml_unavailable_using_cpu => "DirectML 지원 안 함, CPU 사용", "DirectML unavailable. Using CPU.";
    cannot_load_model_with_cuda => "--model CUDA 로드 실패", "Cannot load --model with CUDA";
    gpu_unavailable_using_cpu(e:impl Display) [e=e] => "GPU 준비 안 됨, CPU 사용: {e}", "GPU unavailable. Using CPU: {e}";
    cannot_prepare_model_for_cuda => "--model CUDA 준비 실패", "Cannot prepare --model for CUDA";
    cuda_unavailable_using_cpu(e:impl Display) [e=e] => "CUDA 사용 불가, CPU 사용: {e}", "CUDA unavailable. Using CPU: {e}";
    connect_a_microphone_and_restart => "마이크가 없습니다. 연결 후 다시 시작하세요.", "Connect a microphone and restart.";
    saved_microphone_unavailable_using_the_default => "저장된 마이크가 없어 기본 장치를 사용합니다.", "Saved microphone unavailable. Using the default.";
    audio_reset_after_an_error => "panic, 녹음 초기화", "Audio reset after an error";
    arm_supports_cpu_only_use_device => "ARM64 버전은 CPU만 지원합니다. --device cpu를 사용하세요.", "ARM64 supports CPU only. Use --device cpu.";
    using_the_previous_microphone(e:impl Display) [e=e] => "마이크를 못 열어 전에 쓰던 마이크로 듣습니다: {e}", "Using the previous microphone: {e}";
    no_input_device_found => "입력 장치를 찾을 수 없습니다", "No input device found";
    cannot_open_source_path => "원본 경로를 열 수 없습니다", "Cannot open source path";
    cannot_check_file_attributes => "원본 파일 속성을 확인할 수 없습니다", "Cannot check file attributes";
    symbolic_links_and_junctions_are_not => "심볼릭 링크와 정션은 사용할 수 없습니다", "Symbolic links and junctions are not allowed";
    invalid_file_or_folder_type => "원본 파일 또는 폴더 형식이 잘못되었습니다", "Invalid file or folder type";
    cannot_open_source_check_cloud_download => "원본을 열 수 없습니다. 클라우드 파일의 다운로드 상태를 확인하세요", "Cannot open source. Check cloud download status.";
    unsupported_model_file => "허용되지 않은 모델 파일", "Unsupported model file";
    file_exceeds_gb => "파일이 1 GB를 넘습니다", "File exceeds 1 GB";
    model_too_large => "모델 크기 한도 초과", "Model too large";
    file_size_changed => "파일 크기가 바뀌었습니다", "File size changed";
    incomplete_file => "파일이 잘렸습니다", "Incomplete file";
    zip_too_large => "ZIP 크기 한도 초과", "ZIP too large";
    invalid_zip_or_missing_files => "ZIP 파일 구조 또는 필수 파일 오류", "Invalid ZIP or missing files";
    missing_or_empty_encoder_decoder_mel => "encoder, decoder, mel_filters 또는 vocab 파일이 없거나 비어 있습니다", "Missing or empty encoder, decoder, mel_filters or vocab";
    no_compatible_int_or_gpu_int => "이 PC에서 사용할 int8 또는 gpu_int8 모델이 없습니다", "No compatible int8 or gpu_int8 model";
    canceled => "취소했습니다", "Canceled";
    downloading_cancel(pct:impl Display,arg0:impl Display) [arg0,pct=pct] => "{} 받는 중 {pct}% · 취소", "Downloading {} {pct}% · Cancel";
    copying_model_cancel => "모델 복사 중 · 취소", "Copying model · Cancel";
    file_not_found => "파일이 없습니다", "File not found";
    testing_recognition_cancel => "음성 인식 검사 중 · 취소", "Testing recognition · Cancel";
    apply_another_model_first => "사용 중인 모델입니다. 다른 모델을 먼저 적용하세요.", "Apply another model first.";
    remove_from_this_pc(arg0:impl Display) [arg0] => "‘{}’ 모델을 이 PC에서 삭제할까요?", "Remove “{}” from this PC?";
    remove_custom_model => "내 모델 삭제", "Remove custom model";
    checking_model_cancel => "모델 확인 중 · 취소", "Checking model · Cancel";
    check_that_your_hugging_face_token(e:impl Display) [e=e] => "{e} 이 PC의 Hugging Face 로그인 정보(토큰)가 이 저장소에 접근할 수 있는지 확인하세요.", "{e} Check that your Hugging Face token has access to this repository.";
    cannot_create_event => "이벤트 생성 실패", "Cannot create event";
    cannot_register_settings_event => "설정 이벤트 등록 실패", "Cannot register settings event";
    cannot_signal_readiness => "준비 신호 실패", "Cannot signal readiness";
    cannot_create_window(arg0:impl Display) [arg0] => "창 생성 오류 {}", "Cannot create window {}";
    soritype_dictation => "soritype 받아쓰기", "soritype dictation";
    original_replacement_n => "# 잘못 나온 말 => 바꿀 말\n", "# original => replacement\n";
    cannot_open_replacements => "사전을 열 수 없습니다", "Cannot open replacements";
    wait_for_the_update_to_finish => "업데이트가 끝난 뒤 변경하세요.", "Wait for the update to finish.";
    preparing_cancel => "준비 중 · 취소", "Preparing · Cancel";
    cannot_copy_diagnostics => "진단 정보를 복사하지 못했습니다", "Cannot copy diagnostics";
    diagnostics_copied => "진단 정보를 복사했습니다.", "Diagnostics copied.";
    wait_for_the_device_change_to => "장치 전환이 끝난 뒤 업데이트하세요.", "Wait for the device change to finish.";
    cannot_open_release_page => "릴리스 페이지 열기 실패", "Cannot open release page";
    cannot_change_devices_with_model => "--model 지정 중에는 장치를 바꿀 수 없어요", "Cannot change devices with --model";
    restarting_after_dictation_and_typing_finish => "녹음과 글 입력이 끝나면 다시 시작합니다.", "Restarting after dictation and typing finish.";
    preparing => "준비 중", "Preparing";
    control_thread_stopped => "제어 스레드 종료", "Control thread stopped";
    model_recovery_needed_settings_models(arg0:impl Display) [arg0] => "모델 복구 필요 · 설정 → 모델에서 {}", "Model recovery needed · Settings > Models: {}";
    choose_another_model => "다른 모델을 선택하세요", "Choose another model";
    preparing_engine => "엔진 준비 중", "Preparing engine";
    waiting_for_gpu => "GPU 준비 대기 중", "Waiting for GPU";
    settings_models(arg0:impl Display) [arg0] => "설정 → 모델에서 {}", "Settings > Models: {}";
    download_about_mb_of_model_files(arg0:impl Display) [arg0] => "모델과 필요한 라이브러리를 약 {} MB 받습니다. 계속할까요?", "Download about {} MB of model files and libraries?";
    add_a_model => "내 모델 추가", "Add a model";
    cannot_add_model(e:impl Display) [e=e] => "모델을 추가하지 못했습니다. {e}", "Cannot add model. {e}";
    ready_restarting_after_dictation_and_typing => "준비 완료 · 녹음과 글 입력이 끝나면 다시 시작합니다.", "Ready. Restarting after dictation and typing finish.";
    prepare_the_model_again => "모델을 다시 준비하세요.", "Prepare the model again.";
    keeping_the_current_model => "기존 모델을 계속 사용합니다.", "Keeping the current model.";
    cpu_unavailable_retry => "CPU 준비 안 됨 · 다시 시도", "CPU unavailable · Retry";
    already_running_check_the_tray_icon => "이미 실행 중입니다. 트레이 아이콘을 확인하세요.", "Already running. Check the tray icon.";
    checking_model => "모델 확인 중", "Checking model";
    control_thread_error => "제어 스레드 오류", "Control thread error";
    message_loop_ended => "메시지 루프 종료", "Message loop ended";
    standard_original => "표준 · 원본", "Standard · Original";
    light => "경량", "Light";
    tiny => "초경량", "Tiny";
    right_ctrl_including_hanja => "오른쪽 Ctrl (한자 키로 잡히는 경우 포함)", "Right Ctrl (including Hanja)";
    right_alt_including_hangul => "오른쪽 Alt (한/영 키로 잡히는 경우 포함)", "Right Alt (including Hangul)";
    apply_custom_model => "내 모델 적용", "Apply custom model";
    apply(arg0:impl Display) [arg0] => "{} 적용", "Apply {}";
    custom_name(arg0:impl Display) [arg0] => "내 모델 · {}", "My model · {}";
    custom(arg0:impl Display) [arg0] => "{} (직접 지정)", "{} (custom)";
    disabled => "쓰지 않음", "Disabled";
    automatic_recommended => "자동 (추천)", "Automatic (recommended)";
    standard_keyboard => "일반 키보드", "Standard keyboard";
    no_release_signal_for_hangul_or => "한/영·한자 키에서 뗌 신호가 없는 키보드", "No release signal for Hangul or Hanja";
    windows_default_microphone => "Windows 기본 마이크", "Windows default microphone";
    offline_using_default(name:impl Display) [name=name] => "{name} (연결 안 됨 · 기본 마이크로 듣는 중)", "{name} (offline · using default)";
    press_keys_now => "지금 키를 누르세요…", "Press keys now…";
    set_shortcut => "누르는 키로 지정…", "Set shortcut…";
    no_checks_yet => "아직 확인하지 않았습니다.", "No checks yet.";
    last_checked(t:impl Display) [t=t] => "마지막 확인: {t}", "Last checked: {t}";
    checking => "확인하는 중…", "Checking…";
    up_to_date(arg0:impl Display) [arg0] => "없습니다. 지금 버전이 최신입니다{}.", "Up to date{}.";
    checked(t:impl Display) [t=t] => "({t} 확인)", "(checked {t})";
    is_available(ver:impl Display,arg0:impl Display) [arg0,ver=ver] => "{ver} 이 나왔습니다.{}", "{ver} is available.{}";
    downloading(ver:impl Display,arg0:impl Display) [arg0,ver=ver] => "{ver} 을 받는 중… {}%", "Downloading {ver}… {}%";
    installing_soritype_will_restart_shortly(ver:impl Display) [ver=ver] => "{ver} 설치를 시작했습니다. soritype 이 잠깐 꺼졌다가 다시 켜집니다.", "Installing {ver}. soritype will restart shortly.";
    check_failed(error:impl Display) [error=error] => "확인하지 못했습니다: {error}", "Check failed: {error}";
    about_mb_the_app_restarts_automatically(arg0:impl Display) [arg0] => "약 {} MB를 받습니다. 업데이트 후 자동으로 다시 시작합니다. 설정·바꾸기 사전·모델은 유지합니다.", "About {} MB. The app restarts automatically and keeps settings, replacements and models.";
    the_app_restarts_automatically_and_keeps => "업데이트 후 자동으로 다시 시작합니다. 설정·바꾸기 사전·모델은 유지합니다.", "The app restarts automatically and keeps settings, replacements and models.";
    for_a_source_checkout_run_git => "저장소에서 쓰고 있다면 git pull 후 setup.cmd를 실행하세요.", "For a source checkout, run git pull and then setup.cmd.";
    command_line => "명령줄 지정", "Command line";
    custom_folder => "내 모델(폴더)", "Custom (folder)";
    custom_hugging_face => "내 모델(Hugging Face)", "Custom (Hugging Face)";
    diagnostics(version:impl Display,model:impl Display,arg0:impl Display,arg1:impl Display,arg2:impl Display,arg3:impl Display) [arg0,arg1,arg2,arg3,version=version,model=model] => "soritype {version} · {} · {model} · 음성 인식: {} · 받아쓰기: {} · 화면: {}", "soritype {version} · {} · {model} · Device: {} · Dictation: {} · UI: {}";
    command_line_model => "명령줄에서 지정한 모델", "Command-line model";
    added_from_folder_or_zip => "폴더 또는 ZIP에서 추가", "Added from folder or ZIP";
    footer(version:impl Display,device:impl Display,arg0:impl Display) [arg0,version=version,device=device] => "soritype {version} · {} · 음성 인식: {device}", "soritype {version} · {} · Device: {device}";
    listening_s(seconds:f64,arg0:impl Display) [arg0,seconds=seconds] => "듣는 중  {seconds:4.1}s{}", "Listening  {seconds:4.1}s{}";
    press_to_stop(c:impl Display) [c=c] => "  · {c} 다시 누르면 끝", "  · Press {c} to stop";
    transcribing => "받아쓰는 중…", "Transcribing…";
    ready(info:impl Display) [info=info] => "받아쓰기 준비됨 · {info}", "Ready · {info}";
    text_inserted => "입력했습니다", "Text inserted";
    no_speech_detected => "말소리가 없어요", "No speech detected";
    window_changed_paste_with_ctrl_v => "창이 바뀌어 클립보드에 넣었어요 (Ctrl+V)", "Window changed. Paste with Ctrl+V.";
    key_held_down_paste_with_ctrl => "키가 눌려 있어 클립보드에 넣었어요 (Ctrl+V)", "Key held down. Paste with Ctrl+V.";
    cannot_type_here_copied_to_clipboard => "이 창에는 입력할 수 없어요 · 클립보드에 넣음", "Cannot type here. Copied to clipboard.";
    cannot_type_or_copy_text => "입력도 클립보드 저장도 못 했어요", "Cannot type or copy text";
    press_one_or_two_keys_to => "키 한 개 또는 두 개를 함께 누르세요 (Esc 취소)", "Press one key or two keys together (Esc cancels)";
    press_a_shortcut_key_esc_cancels => "단축키로 쓸 키를 누르세요  (Esc 취소)", "Press a shortcut key (Esc cancels)";
    types_text_choose_another_key(info:impl Display) [info=info] => "{info} 은(는) 글자가 입력돼 못 써요 · 다른 키", "{info} types text. Choose another key.";
    is_in_use_choose_another_key(info:impl Display) [info=info] => "{info} 은(는) 다른 모드에서 쓰는 키예요 · 다른 키", "{info} is in use. Choose another key.";
    shortcut_change_canceled => "단축키 변경 취소", "Shortcut change canceled";
    hold_to_talk(info:impl Display) [info=info] => "단축키: {info} 길게 누르고 말하기", "Hold {info} to talk";
    toggle_disabled => "켜고 끄기 모드 끔", "Toggle disabled";
    press_to_start_or_stop(info:impl Display) [info=info] => "켜고 끄기: {info} 한 번 누르면 시작, 다시 누르면 끝", "Press {info} to start or stop";
    error(arg0:impl Display) [arg0] => "오류: {}", "Error: {}";
    listening_width(arg0:impl Display) [arg0] => "듣는 중  00.0s{}", "Listening  00.0s{}";
    cannot_initialize_file_picker => "파일 선택 초기화 실패", "Cannot initialize file picker";
    cannot_open_file_picker => "파일 선택 창을 열 수 없습니다", "Cannot open file picker";
    model_zip => "모델 ZIP", "Model ZIP";
    cannot_read_selected_path => "선택한 경로를 읽을 수 없습니다", "Cannot read selected path";
    match_the_revision_in_the_url => "주소의 버전과 버전 칸이 다릅니다. 둘을 맞추거나 버전 칸을 비우세요.", "Match the revision in the URL or clear the revision field.";
    enter_owner_name_or_a_hugging => "저장소는 사용자/이름 또는 Hugging Face 주소로 입력하세요. 버전에는 영문, 숫자, 점, 밑줄, 하이픈, 슬래시를 쓸 수 있습니다.", "Enter owner/name or a Hugging Face URL. Use letters, digits, dots, underscores, hyphens and slashes for the revision.";
    check_repository_and_revision => "저장소와 버전을 확인하세요", "Check repository and revision";
    name => "이름", "Name";
    repository_owner_name => "저장소 (사용자/이름)", "Repository (owner/name)";
    revision_default_main => "버전 (revision, 비우면 main)", "Revision (default: main)";
    token_private_only => "토큰 (비공개 저장소만)", "Token (private only)";
    use_another_token => "다른 토큰 쓰기", "Use another token";
    using_your_hugging_face_login_on => "이 PC의 Hugging Face 로그인 정보를 씁니다.", "Using your Hugging Face login on this PC.";
    a_blank_name_uses_the_revision => "이름을 비우면 버전 이름을 씁니다.\r\n공개 저장소는 토큰이 필요 없습니다.", "A blank name uses the revision.\r\nPublic repositories need no token.";
    selected_path => "선택한 경로", "Selected path";
    models_found => "찾은 모델", "Models found";
    add => "추가", "Add";
    cancel => "취소", "Cancel";
    lecture_v => "강의 v2", "Lecture v2";
    cpu_model_int => "CPU 모델(int8)", "CPU model (int8)";
    cpu_model_int_r_ngpu_model => "CPU 모델(int8)\r\nGPU 모델(gpu_int8)", "CPU model (int8)\r\nGPU model (gpu_int8)";
    cannot_open_model_dialog => "추가 창을 열 수 없습니다", "Cannot open model dialog";
    gpu_model_gpu_int => "GPU 모델(gpu_int8)", "GPU model (gpu_int8)";
    no_int_or_gpu_int_found => "int8 또는 gpu_int8을 찾지 못했습니다.", "No int8 or gpu_int8 found.";
    gpu_unavailable_retry => "GPU 준비 안 됨 · 다시 시도", "GPU unavailable · Retry";
    download_mb(arg0:impl Display,arg1:impl Display) [arg0,arg1] => "{} · {} MB 받기", "{} · Download {} MB";
    model_up_to_mb(arg0:impl Display,arg1:impl Display,arg2:impl Display) [arg0,arg1,arg2] => "{} 모델{} · 최대 {} MB 받기", "{} model{} · Up to {} MB";
    runtime => "·런타임", " + runtime";
    checking_gpu => "GPU 확인 중", "Checking GPU";
    older_model_download_new_model_mb => "이전 모델 사용 중 · 새 모델 받기 (496 MB)", "Older model · Download new model (496 MB)";
    restore_your_gpu_model => "사용자 GPU 모델 복구 필요", "Restore your GPU model";
    cannot_save_model_verification => "모델 검증 기록을 저장하지 못했습니다.", "Cannot save model verification.";
    restore_the_model_from_its_original => "사용자 모델을 원래 저장소에서 복구하세요", "Restore the model from its original repository";
    download_progress(arg0:impl Display,arg1:impl Display) [arg0,arg1] => "{} {}% · 취소", "{} {}% · Cancel";
    gpu_libraries => "GPU 라이브러리", "GPU libraries";
    models => "모델", "Models";
    no_custom_model_for_this_device => "해당 장치용 내 모델이 없습니다", "No custom model for this device";
    restore_your_model_from_its_original => "사용자 모델은 원래 저장소에서 복구하세요", "Restore your model from its original repository";
    start_at_login => "자동 실행", "Start at login";
    cannot_read_run_key(code:impl Display) [code=code] => "Run 읽기 오류 {code}", "Cannot read Run key ({code})";
    cannot_open_run_key(rc:impl Display) [rc=rc] => "Run 열기 오류 {rc}", "Cannot open Run key ({rc})";
    cannot_write_run_key(rc:impl Display) [rc=rc] => "Run 쓰기 오류 {rc}", "Cannot write Run key ({rc})";
    startup_entry_belongs_to_another_app => "기존 자동 실행 항목이 다른 앱을 가리킵니다.", "Startup entry belongs to another app.";
    invalid_app_path => "실행 경로 오류", "Invalid app path";
    hold_suffix => " 길게 누르고 말하기", " to talk";
    short_hold_suffix => " 길게", " to talk";
    tray_hold(arg0:impl Display) [arg0] => "{} 길게 누르고 말하기", "Hold {} to talk";
    to_toggle(arg0:impl Display) [arg0] => " · {} 켜고 끄기", " · {} to toggle";
    update_to(ver:impl Display) [ver=ver] => "새 버전 {ver} 업데이트…", "Update to {ver}…";
    tray_hold_device(arg0:impl Display,arg1:impl Display) [arg0,arg1] => "{} 길게 누르고 말하기 ({})", "Hold {} to talk ({})";
    tray_toggle(arg0:impl Display) [arg0] => "{} 한 번 누르면 시작, 다시 누르면 끝", "Press {} to start or stop";
    settings => "설정…", "Settings…";
    open_replacements => "바꾸기 사전 열기", "Open replacements";
    quit => "종료", "Quit";
    tray_icon_error => "트레이 아이콘 오류", "Tray icon error";
    shortcuts => "단축키", "Shortcuts";
    dictation => "받아쓴 글", "Dictation";
    mic_startup => "마이크·시작", "Mic and startup" ;
    update_button => "업데이트","Update";
    updates => "업데이트", "Updates";
    soritype_settings => "soritype 설정", "soritype settings";
    hold_label => "길게 누르고 말하기", "Hold to talk";
    hold_the_key_to_speak_release => "이 키를 누르고 있는 동안 듣고, 떼면 받아 적어 커서 자리에 넣습니다. 짧게 누르거나 다른 키와 함께 누르면 원래 키로 동작합니다.", "Hold the key to speak. Release to insert text. A tap or key combination still works as usual.";
    toggle => "한 번 눌러 켜고 끄기", "Toggle";
    press_once_to_start_again_to => "한 번 누르면 듣기 시작하고, 다시 누르면 받아 적습니다. 길게 말할 때 편합니다. Esc를 누르면 취소합니다. 어느 방식이든 한 번에 2분까지 듣습니다.", "Press once to start, again to finish. Esc cancels. Both modes record up to two minutes.";
    keyboard_type => "키보드 종류", "Keyboard type";
    only_for_korean_keyboards_auto_checks => "한/영·한자 키를 단축키로 쓸 때만 상관있습니다. 한/영·한자 키를 뗄 때 신호가 오는지 자동으로 알아냅니다. 키를 떼도 받아쓰기가 끝나지 않거나 한/영 전환이 잘 안 되면 직접 고르세요.", "Only for Korean keyboards. Auto checks for Hangul and Hanja key releases. Select a type if recording will not stop or the Hangul key fails to switch between Korean and English.";
    remove_fillers_and_repeats => "군말·반복 지우기", "Remove fillers and repeats";
    clean_help => "‘어어’, ‘음음’ 같은 군말과 ‘그 그’처럼 더듬은 말을 지웁니다.", "Ask the model to omit hesitations and repeated words. Results vary by language.";
    add_a_trailing_space => "끝에 띄어쓰기 붙이기", "Add a trailing space";
    space_help => "이어서 받아쓴 글과 붙지 않게 끝에 빈칸을 하나 넣습니다.", "Separate consecutive dictations. Japanese and Chinese skip this space.";
    insert_text => "넣는 방식", "Insert text";
    paste_fast => "붙여넣기 (빠름)", "Paste (fast)";
    type_without_clipboard => "글자 입력 (클립보드 안 씀)", "Type without clipboard";
    paste_help => "붙여넣기는 클립보드를 잠깐 빌려 쓰고 원래 내용을 되돌려 놓습니다. 붙여넣기가 잘 안 되는 프로그램에서는 글자 입력을 고르세요. 긴 글은 조금 느립니다.", "Paste restores the clipboard. If paste fails, try typing. Long text may take longer.";
    replacements => "바꾸기 사전", "Replacements";
    open => "열기", "Open";
    dictionary_help => "자주 틀리는 말을 원하는 말로 고칩니다. 한 줄에 ‘틀린 말 => 바꿀 말’로 적고 저장하면 바로 적용됩니다. 오른쪽을 비우면 그 말을 지웁니다.", "Save one original => replacement per line. A blank right side deletes the phrase only with Remove fillers and repeats on.";
    microphone => "사용할 마이크", "Microphone";
    changes_apply_next_time_you_dictate => "마이크는 다음 받아쓰기부터 적용됩니다. 새 마이크는 앱을 다시 켜면 표시됩니다.", "Changes apply next time you dictate. Restart to list new microphones.";
    start_soritype_with_windows => "Windows를 켜면 soritype도 함께 켜기", "Start soritype with Windows";
    settings_are_saved_automatically => "설정은 자동 저장됩니다.", "Settings are saved automatically.";
    copy_diagnostics => "진단 정보 복사", "Copy diagnostics";
    copies_version_languages_model_type_and => "앱 버전, 언어, 모델 종류와 장치를 복사합니다. 내 모델 이름과 경로는 제외합니다.", "Copies version, languages, model type and device. Excludes custom names and paths.";
    notify_me_of_new_versions => "새 버전이 나오면 알려 주기", "Notify me of new versions";
    checks_github_once_a_day_for => "하루 한 번 GitHub 에 최신 버전 번호만 물어봅니다. 음성이나 받아쓴 글은 보내지 않습니다.", "Checks GitHub once a day for the version number. No audio or text is sent.";
    installed => "지금 버전", "Installed";
    available => "새 버전", "Available";
    check_now => "지금 확인", "Check now";
    release_notes => "바뀐 점 보기", "Release notes";
    current_model => "지금 쓰는 모델", "Current model";
    choose_model => "모델 고르기", "Choose model";
    apply_button => "적용", "Apply";
    remove_model => "이 모델 삭제", "Remove model";
    device => "음성 인식 장치", "Device";
    folder => "폴더…", "Folder…";
    close => "닫기", "Close";
    cannot_create_control(class:impl Display) [class=class] => "컨트롤 생성 오류 {class}", "Cannot create control {class}";
    apply_a_different_model_before_removing => "지금 쓰는 모델은 다른 모델로 바꾼 뒤 삭제할 수 있습니다.", "Switch models to remove this one. Tiny supports Korean only.";
    cpu_only_restart_required_powered_by => "CPU 전용 · 적용하면 앱이 다시 시작됩니다. Powered by Moonshine AI", "CPU only · Restart required. Powered by Moonshine AI";
    cpu_only_restarts_after_dictation_and => "CPU 전용 · 적용하면 녹음과 글 입력이 끝난 뒤 앱이 다시 시작됩니다.", "CPU only. Restarts after dictation and typing. Tiny supports Korean only.";
    restarts_after_dictation_and_typing_finish => "적용하면 녹음과 글 입력이 끝난 뒤 앱이 다시 시작됩니다.", "Restarts after dictation and typing. Tiny supports Korean only.";
    recognition_test_failed_model_was_not => "정답 시험을 통과하지 못해 모델을 추가하지 않았습니다.", "Recognition test failed. Model was not added.";
    import_a_fine_tuned_model_source => "직접 미세조정한 모델을 가져옵니다. 원본은 그대로 둡니다.", "Import a fine-tuned model. Source files stay intact.";
    invalid_file_path => "파일 경로 오류", "Invalid file path";
    linked_partial_file_rejected => "부분 파일 링크 거부", "Linked partial file rejected";
    absolute_path_required => "절대 경로 필요", "Absolute path required";
    links_and_junctions_in_the_install => "설치 폴더 안의 정션이나 링크를 사용할 수 없습니다", "Links and junctions in the install folder are not allowed";
    reparse_point_or_long_path => "재분석 지점 또는 긴 경로", "Reparse point or long path";
    link_rejected => "링크 거부", "Link rejected";
    invalid_or_duplicate_path => "잘못되거나 중복된 경로", "Invalid or duplicate path";
    duplicate_path => "중복 경로", "Duplicate path";
    invalid_path => "경로 오류", "Invalid path";
    invalid_archive_size => "압축 크기 오류", "Invalid archive size";
    archive_exceeds_extraction_limit => "해제 한도 초과", "Archive exceeds extraction limit";
    invalid_entry_size => "멤버 크기 오류", "Invalid entry size";
    archive_too_large => "압축 크기 초과", "Archive too large";
    cannot_restore_previous_folder => "이전 폴더 복구 실패", "Cannot restore previous folder";
    mib_required_mib_available(arg0:impl Display,arg1:impl Display) [arg0,arg1] => "{} MiB 필요, {} MiB 남음", "{} MiB required, {} MiB available";
    nvidia_driver_not_found => "NVIDIA 드라이버를 찾을 수 없습니다", "NVIDIA driver not found";
    a_cuda_driver_is_required(arg0:impl Display) [arg0] => "CUDA 13 지원 드라이버가 필요합니다 ({})", "A CUDA 13 driver is required ({})";
    unsupported_gpu_sm(arg0:impl Display) [arg0] => "지원하지 않는 GPU입니다 (SM {})", "Unsupported GPU (SM {})";
    gpu_timeout => "GPU 응답 시간 초과", "GPU timeout";
    gpu_details => "GPU 정보", "GPU details";
    prepare_gpu_up_to_mb(arg0:impl Display) [arg0] => "GPU 준비 · 최대 {} MB 받기", "Prepare GPU · Up to {} MB";
    copied_file_differs => "복사한 파일이 다릅니다", "Copied file differs";
    runtime_path => "runtime 경로", "Runtime path";
    invalid_runtime_file(arg0:impl Display) [arg0] => "기본 runtime 파일 오류: {}", "Invalid runtime file: {}";
    gpu_runtime_verification_failed => "GPU runtime 검증 실패", "GPU runtime verification failed";
    gpu_runtime_changed => "GPU runtime 변경 감지", "GPU runtime changed";
    response_timed_out => "응답이 너무 늦습니다", "Response timed out";
    invalid_url => "주소 오류", "Invalid URL";
    https_required => "HTTPS 주소만 허용합니다", "HTTPS required";
    missing_redirect_url => "이동 주소 없음", "Missing redirect URL";
    too_many_redirects => "리디렉션 한도 초과", "Too many redirects";
    http_check_repository_and_access(arg0:impl Display) [arg0] => "HTTP {} · 저장소와 접근 권한을 확인하세요", "HTTP {} · Check repository and access";
    response_too_large => "응답이 너무 큽니다", "Response too large";
    file_timed_out => "파일 시간 초과", "File timed out";
    invalid_resume_position => "이어받기 위치 오류", "Invalid resume position";
    invalid_resume_response => "이어받기 응답 오류", "Invalid resume response";
    invalid_response_length => "응답 길이 오류", "Invalid response length";
    download_too_large => "다운로드 크기 초과", "Download too large";
    incorrect_download_length => "다운로드 길이 오류", "Incorrect download length";
    invalid_manifest_id => "manifest ID 오류", "Invalid manifest ID";
    invalid_authentication_url => "인증 주소 오류", "Invalid authentication URL";
    cannot_start_installer => "설치기를 시작하지 못했습니다", "Cannot start installer";
    download_failed => "받지 못했습니다", "Download failed";
    installation_not_found_run_the_installer => "설치된 soritype을 찾지 못했습니다. 설치 파일로 직접 업데이트하세요", "Installation not found. Run the installer to update.";
    invalid_custom_model_hash => "개인 모델 해시 오류", "Invalid custom model hash";
    missing_model_hash_in_sha_sums => "SHA256SUMS.txt에 모델 해시가 없습니다", "Missing model hash in SHA256SUMS.txt";
    invalid_repository_or_revision => "저장소 또는 revision 오류", "Invalid repository or revision";
    download_your_model_again_from_its => "사용자 모델은 원래 저장소에서 다시 받아 주세요", "Download your model again from its original repository";
    runtime_folder_required => "runtime 폴더 필요", "Runtime folder required";
    invalid_option => "옵션 오류", "Invalid option";
    unknown_option => "알 수 없는 옵션", "Unknown option";
    missing_option_value => "옵션 값 누락", "Missing option value";
    duplicate_option => "중복 옵션", "Duplicate option";
    silero_file_required => "Silero 파일이 필요합니다", "Silero file required";
    invalid_temporary_folder => "잘못된 임시 폴더", "Invalid temporary folder";
    invalid_installation_path => "설치 경로 오류", "Invalid installation path";
    device_test_failed(c:impl Display) [c=c] => "장치 자체 시험 실패 ({c})", "Device test failed ({c})";
    sha_mismatch => "SHA-256 불일치", "SHA-256 mismatch";
    model_or_package_verification_failed => "모델 또는 패키지 검증 실패", "Model or package verification failed";
    unknown_installed_version => "지금 버전을 알 수 없습니다", "Unknown installed version";
    invalid_github_response => "GitHub 응답 오류", "Invalid GitHub response";
    invalid_github_list => "GitHub 목록 오류", "Invalid GitHub list";
    no_app_release_found => "앱 릴리스를 찾지 못했습니다", "No app release found";
    no_update_package_yet_for(version:impl Display) [version=version] => "새 버전 {version} 의 업데이트 파일이 아직 없습니다", "No update package yet for {version}";
    invalid_update_url => "업데이트 파일 주소가 이상합니다", "Invalid update URL";
    invalid_update_size => "업데이트 파일 크기가 이상합니다", "Invalid update size";
    invalid_update_checksum => "업데이트 파일 지문 오류", "Invalid update checksum";
    last_check_time(arg0:impl Display,arg1:impl Display,arg2:impl Display,arg3:impl Display) [arg0,arg1,arg2,arg3] => "{}월 {}일 {}:{:02}", "{}/{} {}:{:02}";
    check_your_internet_connection => "인터넷 연결을 확인하세요", "Check your internet connection";
    no_release_list => "릴리스 목록 없음", "No release list";
    version_is_available_click_the_tray(ver:impl Display) [ver=ver] => "새 버전 {ver} 이 나왔습니다. 트레이 아이콘을 눌러 업데이트하세요.", "Version {ver} is available. Click the tray icon to update.";
    quit_the_running_instance_of_soritype => "이미 실행 중입니다. 기존 soritype를 종료하세요.", "Quit the running instance of soritype first.";
    language_settings_error(e:impl Display) [e=e] => "언어 설정을 읽거나 저장하지 못했습니다: {e}", "Could not read or save language settings: {e}";
    tiny_language_error => "초경량은 한국어만 지원합니다. --lang ko 또는 --model-size standard를 사용하세요.", "Tiny supports Korean only. Use --lang ko or --model-size standard.";
    tiny_folder_error => "이 모델은 한국어만 지원합니다. 다른 모델 폴더 또는 --lang ko를 사용하세요.", "This model supports Korean only. Use another model folder or --lang ko.";
    unsupported_language => "지원하지 않는 --lang 값입니다. --help에서 언어 코드를 확인하세요.", "Unsupported --lang. See --help for language codes.";
    autostart_label => "자동 실행", "Start at sign-in";
    autostart_on => "켬", "On";
    other_startup_entry => "다른 앱 항목이 있음", "Another app uses this entry";
    language => "받아쓰기 언어", "Language";
    korean => "한국어", "Korean";
    tiny_is_available_only_for_korean => "초경량은 한국어만 지원합니다. 다른 언어는 모델 탭에서 표준이나 경량으로 바꾸면 쓸 수 있습니다.", "Tiny supports Korean only. To use another language, switch to Standard or Light in Models.";
}
#[cfg(any(test, feature = "measure"))]
#[allow(dead_code)]
mod fixtures {
    use super::ko;
    messages! {
        conference_room_digital_microphone_array_usb => "회의실 원격 회의용 디지털 마이크 배열 USB Audio Device ", "Conference room digital microphone array USB Audio Device ";
        check_your_network_connection_and_try => "네트워크 연결을 확인한 다음 잠시 후 다시 시도하세요. ", "Check your network connection and try again later. ";
        offline => "미연결", "Offline";
        retry => "재시도", "Retry";
        downloading_gpu_int_cancel => "gpu_int8 받는 중 42% · 취소", "Downloading gpu_int8 42% · Cancel";
        left_ctrl_win => "왼쪽 Ctrl + Win", "Left Ctrl + Win";
    }
}
#[cfg(feature = "measure")]
pub use fixtures::*;
