#!/usr/bin/env python3
"""The two Python steps of dev/site-shots.sh. Python stdlib only.

  python -I dev/site-shots.py setup               # the :8098 server: wizard, libraries, watch state
  python -I dev/site-shots.py capture [SHOT ...]  # the app's screens as PNGs (all, or dark-home …)

`setup` is safe to re-run. `capture` runs the debug build with a config of its own (yours isn't
touched), signed in to that server, and asks each window for its picture, so nothing has to be
in front and no input is simulated. Windows only.
"""
import json
import os
import shutil
import subprocess
import sys
import time
import urllib.error
import urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
DATA = os.path.join(ROOT, "dev", ".data", "shots")
IDS = os.path.join(DATA, "ids.json")
BASE = "http://localhost:8098"
CLIENT = 'Client="tabbyfin-shots", Device="setup-script", DeviceId="tabbyfin-shots-setup", Version="0.1.0"'
# The app's own device id: `capture` finds its session by it.
DEVICE = "tabbyfin-shots"
FILMS = 9
# A show with its episodes, so the library has TV Shows too: Home's Latest rows split in two and
# the bar gains its tab.
SHOW = "Pioneer One"
EPISODES = 3
# The film whose own frames show (its page's chapters, the player), and its chapters.
FEATURE = "Big Buck Bunny"
CHAPTERS = 6
# Part-watched films for Continue Watching (how far through, last played), and a watched one. The
# episode's date is older, so Home's hero stays a film.
RESUME = [("Tears of Steel", 0.28, "2026-01-02T12:00:00Z"), ("Sintel", 0.33, "2026-01-03T12:00:00Z")]
EPISODE_RESUME = (0, 0.42, "2026-01-01T12:00:00Z")
WATCHED = "Charge"
# Where the player starts, and so where it's paused: a forest scene that isn't bright on a dark
# page.
PLAYER_AT = 275 * 10_000_000

# The window: 1280 x 800 points drawn at 1.35x, the most a 1080p display fits at 16:10.
ZOOM = 1.35
SIZE = (1728, 1080)
# Each page with its `TABBYFIN_ROUTE` and `TABBYFIN_KEYS`. The library is reached through the
# bar (Up to the hero, Up to the bar, Right, Enter), since a route can't know its name.
PAGES = [
    ("home", None, None),
    ("library", None, "wait wait wait wait up up right enter"),
    ("item", "item:{feature}", None),
    ("settings", "settings", None),
]
# Seconds from launch to the picture: sign-in, the page and its images. Home's hero stays on
# its first film meanwhile: it only takes turns while the window has the focus, which a window
# opened from here doesn't get.
SETTLE = 18
# The player pauses itself, since the controls go three seconds into playback and a pause asked
# for over the server doesn't bring them back: Space at 3 + 17 s after launch ("wait" is a
# second), then a moment for the pause to show. Seconds from launch to its picture.
PLAYER_KEYS = "wait*17 space"
PLAYER_SETTLE = 24


def request(path, method="GET", body=None, token=None):
    """The server, retried on 401: it can turn a good token down for a moment after a change to
    its configuration, which it applies by reloading."""
    for attempt in range(5):
        auth = f"MediaBrowser {CLIENT}" + (f', Token="{token}"' if token else "")
        req = urllib.request.Request(
            BASE + path,
            method=method,
            data=json.dumps(body).encode() if body is not None else None,
            headers={"Content-Type": "application/json", "Authorization": auth},
        )
        try:
            with urllib.request.urlopen(req, timeout=60) as resp:
                data = resp.read()
        except urllib.error.HTTPError as error:
            if error.code != 401 or attempt == 4:
                raise
            time.sleep(2)
            continue
        return json.loads(data) if data else None


def wait_until(what, check, tries=120, pause=3):
    for _ in range(tries):
        result = check()
        if result:
            return result
        time.sleep(pause)
    sys.exit(f"gave up waiting for {what}")


def server_info():
    # While starting up, the server answers with plain text or with a partial object.
    try:
        info = request("/System/Info/Public")
    except (urllib.error.URLError, json.JSONDecodeError, ConnectionError):
        return None
    return info if isinstance(info, dict) and "StartupWizardCompleted" in info else None


def setup():
    info = wait_until("the server", server_info, pause=2)
    if not info["StartupWizardCompleted"]:
        request("/Startup/User")
        request("/Startup/User", "POST", {"Name": "dev", "Password": "dev"})
        request("/Startup/Complete", "POST")
    auth = request("/Users/AuthenticateByName", "POST", {"Username": "dev", "Pw": "dev"})
    token, user = auth["AccessToken"], auth["User"]["Id"]

    for name, kind, path in (("Movies", "movies", "Movies"), ("TV Shows", "tvshows", "Shows")):
        if not any(folder["Name"] == name for folder in request("/Library/VirtualFolders", token=token)):
            request(
                f"/Library/VirtualFolders?name={name.replace(' ', '%20')}&collectionType={kind}"
                f"&paths=/media/{path}&refreshLibrary=false",
                "POST",
                {"LibraryOptions": {}},
                token,
            )
        folder = next(f for f in request("/Library/VirtualFolders", token=token) if f["Name"] == name)
        options = folder["LibraryOptions"]
        options.update(
            PreferredMetadataLanguage="en",
            MetadataCountryCode="US",
            EnableChapterImageExtraction=True,
            EnableTrickplayImageExtraction=False,
        )
        request("/Library/VirtualFolders/LibraryOptions", "POST", {"Id": folder["ItemId"], "LibraryOptions": options}, token)
    config = request("/System/Configuration", token=token)
    config.update(ServerName="tabbyfin dev", MinResumeDurationSeconds=0)
    request("/System/Configuration", "POST", config, token)
    request("/Library/Refresh", "POST", token=token)

    def films():
        items = request(f"/Items?userId={user}&Recursive=true&IncludeItemTypes=Movie", token=token)["Items"]
        ready = len(items) == FILMS and all(
            item.get("ImageTags", {}).get("Primary") and item.get("BackdropImageTags") for item in items
        )
        return items if ready else None

    # Posters and backdrops come from TMDb, so this needs the internet the first time.
    ids = {item["Name"]: item["Id"] for item in wait_until("the films and their artwork", films)}
    print(f"{len(ids)} films")

    for task in request("/ScheduledTasks", token=token):
        if task.get("Key") == "RefreshChapterImages" and task.get("State") == "Idle":
            request(f"/ScheduledTasks/Running/{task['Id']}", "POST", token=token)

    def chapter_images():
        chapters = request(f"/Items/{ids[FEATURE]}?userId={user}&fields=Chapters", token=token).get("Chapters", [])
        return len(chapters) == CHAPTERS and all(chapter.get("ImageTag") for chapter in chapters)

    wait_until("the chapter images", chapter_images, tries=60)

    def show():
        series = request(
            f"/Items?userId={user}&Recursive=true&IncludeItemTypes=Series&fields=ImageTags,BackdropImageTags",
            token=token,
        )["Items"]
        match = next((item for item in series if item["Name"] == SHOW), None)
        if not match or not match.get("ImageTags", {}).get("Primary") or not match.get("BackdropImageTags"):
            return None
        episodes = request(
            f"/Items?userId={user}&ParentId={match['Id']}&Recursive=true&IncludeItemTypes=Episode"
            "&SortBy=ParentIndexNumber,IndexNumber",
            token=token,
        )["Items"]
        return (match, episodes) if len(episodes) == EPISODES else None

    _, episodes = wait_until("the show and its episodes", show)
    print(f"1 show, {len(episodes)} episodes")

    for name, share, when in RESUME:
        ticks = request(f"/Items/{ids[name]}?userId={user}", token=token)["RunTimeTicks"]
        body = {"PlaybackPositionTicks": int(ticks * share), "LastPlayedDate": when, "Played": False}
        request(f"/UserItems/{ids[name]}/UserData?userId={user}", "POST", body, token)
    index, share, when = EPISODE_RESUME
    episode = episodes[index]
    ticks = request(f"/Items/{episode['Id']}?userId={user}", token=token)["RunTimeTicks"]
    body = {"PlaybackPositionTicks": int(ticks * share), "LastPlayedDate": when, "Played": False}
    request(f"/UserItems/{episode['Id']}/UserData?userId={user}", "POST", body, token)
    request(f"/UserPlayedItems/{ids[WATCHED]}?userId={user}", "POST", token=token)

    with open(IDS, "w") as f:
        json.dump({"server": info["Id"], "user": user, "feature": ids[FEATURE], "token": token}, f)
    print("server ready")


def write_config(ids, directory, theme, animations):
    """A config signed in to the server, with its token in the file fallback `credentials.rs` reads."""
    shutil.rmtree(directory, ignore_errors=True)
    os.makedirs(os.path.join(directory, "tokens"))
    with open(os.path.join(directory, "tokens", f"{ids['server']}_{ids['user']}"), "w") as f:
        f.write(ids["token"])
    account = (
        f'url = "{BASE}"\nserver_id = "{ids["server"]}"\nuser_id = "{ids["user"]}"\n'
        'username = "dev"\nserver_name = "tabbyfin dev"\n'
    )
    sign_ins = f'device_id = "{DEVICE}"\n\n[server]\n{account}\n[[accounts]]\n{account}'
    with open(os.path.join(directory, "accounts.toml"), "w") as f:
        f.write(sign_ins)
    with open(os.path.join(directory, "config.toml"), "w") as f:
        f.write(
            f'theme = "{theme}"\nanimations = {"true" if animations else "false"}\ncheck_for_updates = false\n'
            f'language = "en"\nui_zoom = {ZOOM}\nwindow_maximized = false\n{sign_ins}\n'
            f"[window_bounds]\nx = 0.0\ny = 0.0\nwidth = {SIZE[0]}.0\nheight = {SIZE[1]}.0\nscale = 1.0\n"
        )


def rewind(ids):
    """Takes the feature back to unwatched, so its page offers Play and Home doesn't list it."""
    body = {"PlaybackPositionTicks": 0, "Played": False}
    request(f"/UserItems/{ids['feature']}/UserData?userId={ids['user']}", "POST", body, ids["token"])


def start_at(ids, ticks):
    """Puts the feature at `ticks`, so the player opens and pauses there."""
    body = {"PlaybackPositionTicks": ticks, "Played": False}
    request(f"/UserItems/{ids['feature']}/UserData?userId={ids['user']}", "POST", body, ids["token"])


def capture(only):
    with open(IDS) as f:
        ids = json.load(f)
    exe = os.path.join(ROOT, "target", "debug", "tabbyfin-egui.exe")
    out = os.path.join(DATA, "png")
    os.makedirs(out, exist_ok=True)
    config = os.path.join(DATA, "app-config")
    shots = [(theme, *page) for theme in ("dark", "light") for page in PAGES]
    # The player is dark in both themes, so it's taken once.
    shots.append(("dark", "player", "play:{feature}", None))
    failed = False
    for theme, name, route, keys in shots:
        shot = f"{theme}-{name}"
        if only and shot not in only:
            continue
        # Settings shows the Animations switch, so it's left on there; elsewhere a still page
        # is the same picture every time.
        write_config(ids, config, theme, animations=name == "settings")
        env = dict(os.environ, TABBYFIN_CONFIG_DIR=config, RUST_LOG="warn")
        for knob in ("TABBYFIN_ROUTE", "TABBYFIN_KEYS"):
            env.pop(knob, None)
        if route:
            env["TABBYFIN_ROUTE"] = route.format(feature=ids["feature"])
        if keys:
            env["TABBYFIN_KEYS"] = keys
        if name == "player":
            # Software frames are in the window's own picture; a GPU overlay needn't be. Space
            # stops the film and brings the controls up.
            env.update(TABBYFIN_VIDEO="software", TABBYFIN_MPV_OPTIONS="ao=null", TABBYFIN_KEYS=PLAYER_KEYS)
            start_at(ids, PLAYER_AT)
        else:
            rewind(ids)
        with open(os.path.join(out, shot + ".log"), "w") as log:
            app = subprocess.Popen([exe], env=env, stdout=subprocess.DEVNULL, stderr=log)
            try:
                time.sleep(PLAYER_SETTLE if name == "player" else SETTLE + (6 if keys else 0))
                script = os.path.join(ROOT, "dev", "shot-window.ps1")
                picture = os.path.join(out, shot + ".png")
                command = ["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", script]
                result = subprocess.run(
                    [*command, picture, "-AppPid", str(app.pid), "-Client"], capture_output=True, text=True
                )
                if result.returncode != 0:
                    failed = True
                print(shot, "ok" if result.returncode == 0 else result.stderr.strip()[:300], flush=True)
            finally:
                subprocess.run(["taskkill", "/T", "/F", "/PID", str(app.pid)], capture_output=True)
                time.sleep(1)
    shutil.rmtree(config, ignore_errors=True)
    rewind(ids)
    if failed:
        sys.exit(1)


if __name__ == "__main__":
    if sys.argv[1:2] == ["setup"]:
        setup()
    elif sys.argv[1:2] == ["capture"]:
        capture(set(sys.argv[2:]))
    else:
        sys.exit(__doc__)
