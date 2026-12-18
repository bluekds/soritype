"""Migration notice for old console commands and pythonw startup entries."""
import sys


if __name__ == "__main__":
    message = "setup.cmd 를 다시 실행하면 Rust 앱으로 바뀝니다. 이후 run_dictate.cmd 로 실행하세요."
    if sys.stdout is None:
        import ctypes
        ctypes.windll.user32.MessageBoxW(None, message, "soritype", 0x40)
    else:
        print(message)
    raise SystemExit(1)
