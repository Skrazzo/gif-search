import argparse
import sys
from importlib.metadata import PackageNotFoundError, version

try:
    __version__ = version("gif-search")
except PackageNotFoundError:
    __version__ = "unknown"


def main() -> None:
    parser = argparse.ArgumentParser(
        prog="gif", description="Find and copy gifs to clipboard"
    )
    parser.add_argument(
        "-v", "--version", action="version", version=f"%(prog)s {__version__}"
    )
    parser.add_argument("query", nargs="*", help="search immediately on launch")
    args = parser.parse_args()

    from gif_searcher.config import NO_KEY_HELP, load_config

    config = load_config()
    if not config.api_key:
        print(NO_KEY_HELP, file=sys.stderr)
        sys.exit(1)

    from PySide6.QtWidgets import QApplication

    from gif_searcher.ui.app import GifSearchApp

    app = QApplication(sys.argv)
    window = GifSearchApp(
        config.api_key, per_page=config.per_page, initial_query=" ".join(args.query)
    )
    window.show()
    sys.exit(app.exec())


if __name__ == "__main__":
    main()
