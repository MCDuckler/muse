#!/usr/bin/env python3
"""Write the SideStore/AltStore source for the native WetOwl app.

Version, build and minimum iOS are read from the ipa's own Info.plist, because
SideStore refuses an install when the source and the file disagree. The app's
top-level version fields are for SideStore, `versions[]` is for AltStore. Older
versions are carried over from --previous, the apps.json being replaced.
"""
import argparse, datetime, hashlib, json, os, plistlib, re, zipfile

REPO = "MCDuckler/muse"
RAW = f"https://raw.githubusercontent.com/{REPO}/ios-source"

ap = argparse.ArgumentParser()
ap.add_argument("--ipa", required=True)
ap.add_argument("--url", required=True, help="where the ipa is downloaded from")
ap.add_argument("--previous", help="the apps.json being replaced, if there is one")
ap.add_argument("--date", help="release date, ISO 8601 (default: now)")
ap.add_argument("--out", required=True)
a = ap.parse_args()

with zipfile.ZipFile(a.ipa) as z:
    name = next(n for n in z.namelist() if re.fullmatch(r"Payload/[^/]+\.app/Info\.plist", n))
    info = plistlib.loads(z.read(name))
with open(a.ipa, "rb") as f:
    sha256 = hashlib.sha256(f.read()).hexdigest()

size = os.path.getsize(a.ipa)
version, build = info["CFBundleShortVersionString"], info["CFBundleVersion"]
date = a.date or datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")

old = []
if a.previous and os.path.exists(a.previous):
    with open(a.previous) as f:
        old = json.load(f)["apps"][0]["versions"]

versions = [{
    "version": version,
    "buildVersion": build,
    "date": date,
    "localizedDescription": f"Build {build}",
    "downloadURL": a.url,
    "size": size,
    "sha256": sha256,
    "minOSVersion": info["MinimumOSVersion"],
}] + [v for v in old if v["buildVersion"] != build][:9]

source = {
    "name": "WetOwl (native)",
    "identifier": "dance.duckduck.wetowl.source",
    "subtitle": "The native WetOwl app for iPhone",
    "website": f"https://github.com/{REPO}",
    "iconURL": f"{RAW}/icon.png",
    "tintColor": "#E4002B",
    "apps": [{
        "name": "WetOwl (native)",
        "bundleIdentifier": info["CFBundleIdentifier"],
        "developerName": "MCDuckler",
        "subtitle": "Your own music server, on your phone.",
        "localizedDescription": "The native WetOwl client: your library, playlists and jams from your own server. "
                                "Installs beside the older Flutter app.",
        "iconURL": f"{RAW}/icon.png",
        "tintColor": "#E4002B",
        "category": "entertainment",
        "version": version,
        "versionDate": date,
        "downloadURL": a.url,
        "size": size,
        "versions": versions,
        "appPermissions": {
            "entitlements": [],
            "privacy": {k: v for k, v in info.items() if re.fullmatch(r"NS\w+UsageDescription", k)},
        },
        "screenshots": [],
    }],
    "news": [],
}
with open(a.out, "w") as f:
    json.dump(source, f, indent=2)
    f.write("\n")
print(f"wrote {a.out}: {version} ({build}), {len(versions)} versions")
