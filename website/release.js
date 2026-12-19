// Public installers listed in the promoted updater manifest.
const downloadPlatforms = {
  windows: { target: "windows-x86_64-nsis", extension: ".exe", description: "x64 · Per-user installer" },
  // The disk image has its own entry so the macOS updater can keep using its .app.tar.gz.
  macos: { target: "darwin-aarch64-dmg", extension: ".dmg", description: "Apple silicon · Disk image" },
  linux: { target: "linux-x86_64", extension: ".deb", description: "x64 · Debian package" },
};

function installerUrl(entry, releaseDirectory, extension) {
  if (typeof entry?.signature !== "string" || !entry.signature.trim() || typeof entry.url !== "string") {
    return null;
  }

  try {
    const url = new URL(entry.url);
    if (url.origin !== releaseDirectory.origin || url.href !== url.origin + url.pathname ||
        !url.pathname.startsWith(releaseDirectory.pathname)) {
      return null;
    }

    const filename = decodeURIComponent(url.pathname.slice(releaseDirectory.pathname.length));
    if (!/^[A-Za-z0-9][A-Za-z0-9._ +()-]*$/.test(filename) || !filename.toLowerCase().endsWith(extension)) {
      return null;
    }
    return url.href;
  } catch {
    return null;
  }
}

function showPlatformStatus(platform, message) {
  document.querySelector(`[data-release-status="${platform}"]`).textContent = message;
}

function showPlatformAvailability(releasePlatforms, releaseDirectory) {
  const platforms = Object.entries(downloadPlatforms);
  if (!platforms.some(([, { target }]) => Object.hasOwn(releasePlatforms, target))) return false;

  for (const [platform, { target, extension, description }] of platforms) {
    if (!Object.hasOwn(releasePlatforms, target)) {
      showPlatformStatus(platform, "No installer for this release.");
      continue;
    }

    const href = installerUrl(releasePlatforms[target], releaseDirectory, extension);
    if (!href) {
      showPlatformStatus(platform, "Installer information is unavailable.");
      continue;
    }

    showPlatformStatus(platform, description);
    const installer = document.querySelector(`[data-release-installer="${platform}"]`);
    installer.href = href;
    installer.hidden = false;
  }

  document.querySelector(".systems").hidden = false;
  return true;
}

async function showRelease() {
  const manifestUrl = new URL("releases/latest.json", document.baseURI);
  const info = document.querySelector("#release-info");
  let release;
  try {
    const response = await fetch(manifestUrl, { cache: "no-store", redirect: "error" });
    if (response.status === 404) {
      info.textContent = "The first public installer hasn’t been published yet.";
      return;
    }
    if (!response.ok) throw new Error("Release feed unavailable");

    release = await response.json();
    if (typeof release?.version !== "string" || !/^(0|[1-9]\d*)(\.(0|[1-9]\d*)){2}$/.test(release.version) ||
        !release.platforms || typeof release.platforms !== "object" || Array.isArray(release.platforms)) {
      throw new Error("Incomplete release");
    }
  } catch {
    info.textContent = "Release information is unavailable. Reload this page to check again.";
    return;
  }

  const releaseDirectory = new URL(`${release.version}/`, manifestUrl);
  const heading = document.querySelector("#release-heading");
  heading.textContent = "PeerSpec " + release.version;
  heading.hidden = false;
  info.hidden = showPlatformAvailability(release.platforms, releaseDirectory);
  if (!info.hidden) {
    info.textContent = "No public installers are available for this release.";
  }

  if (typeof release.notes === "string" && release.notes.trim()) {
    const notes = document.querySelector("#release-notes");
    notes.querySelector("p").textContent = release.notes;
    notes.hidden = false;
  }
}

showRelease();
