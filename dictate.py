"""Migration notice for old console commands and pythonw startup entries."""
import sys


if __name__ == "__main__":
    message = (
        "setup.cmd 를 실행하면 Rust 앱과 자동 실행 항목으로 전환됩니다. 이후 run_dictate.cmd 로 실행하세요.\n"
        "시작 메뉴 바로 가기는 setup.cmd -StartMenu, 바탕 화면 바로 가기는 setup.cmd -Desktop 으로 만드세요."
    )
    if sys.stdout is None:
        import ctypes
        ctypes.windll.user32.MessageBoxW(None, message, "soritype", 0x40 | 0x10000)  # MB_ICONINFORMATION | MB_SETFOREGROUND
    else:
        print(message)
    raise SystemExit(1)
