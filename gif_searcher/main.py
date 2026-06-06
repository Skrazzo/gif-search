import argparse
from importlib.metadata import version, PackageNotFoundError

try:
    __version__ = version("gif")
except PackageNotFoundError:
    __version__ = "unknown"

parser = argparse.ArgumentParser(
    prog="gif", description="Find and copy gifs to clipboard"
)
parser.add_argument(
    "-v", "--version", action="version", version=f"%(prog)s {__version__}"
)
args = parser.parse_args()


def main():
    print("Hello from gif-search!")


if __name__ == "__main__":
    main()
