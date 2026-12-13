(() => {
  "use strict";

  const section = document.querySelector("#download");
  const message = section.querySelector("[role=status]");
  const retry = section.querySelector("button");
  const options = [...section.querySelectorAll("[data-target]")];
  let expires = 0;
  let timer;
  let generation = 0;

  function state(name) {
    clearTimeout(timer);
    expires = 0;
    for (const option of options) {
      const link = option.querySelector("a");
      link.removeAttribute("href");
      link.removeAttribute("download");
      delete link.dataset.digest;
      option.classList.remove("recommended");
      option.querySelector("small").hidden = true;
    }
    retry.hidden = name === "loading";
    message.textContent = message.dataset[name];
  }

  // Do not infer CPU from the legacy browser UA. Some Arm machines appear as x64.
  async function recommend() {
    const data = navigator.userAgentData;
    if (!data?.getHighEntropyValues || data.mobile) return;
    const platform = { Windows: "windows", macOS: "macos" }[data.platform];
    if (!platform) return;
    try {
      const { architecture, bitness } = await data.getHighEntropyValues(["architecture", "bitness"]);
      if (bitness !== "64" || !["x86", "arm"].includes(architecture)) return;
      const target = platform + (architecture === "arm" ? "-arm64" : "-x64");
      const choice = options.find(option => option.dataset.target === target);
      if (choice && expires > Date.now()) {
        choice.classList.add("recommended");
        choice.querySelector("small").hidden = false;
      }
    } catch {
      // CPU hints are optional. All manual choices remain available.
    }
  }

  function checkExpiry() {
    if (!expires) return;
    const remaining = expires - Date.now();
    if (remaining <= 0) state("error");
    else timer = setTimeout(checkExpiry, Math.min(remaining, 2_147_483_647));
  }

  function show(feed) {
    if (feed.schema !== 1) return state("error");
    if (feed.status === "pending" || feed.status === "paused") return state(feed.status);

    // Only the website's own fixed release paths can become links. Check every
    // platform before enabling any, even if this browser could use just one.
    const { version, assets } = feed;
    if (feed.status !== "active" || typeof version !== "string" ||
        !/^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/.test(version) ||
        typeof feed.signature !== "string" || !feed.signature.trim() ||
        typeof feed.notes !== "string" || !Number.isSafeInteger(feed.expires) ||
        feed.expires * 1000 <= Date.now()) return state("error");
    for (const { dataset: { target } } of options) {
      const item = assets?.[target];
      const ext = target === "macos-arm64" ? ".dmg" : "-setup.exe";
      if (item?.file !== "seere-" + version + "-" + target + ext ||
          !Number.isSafeInteger(item.size) || item.size <= 0 ||
          typeof item.sha256 !== "string" || !/^[0-9a-f]{64}$/.test(item.sha256)) return state("error");
    }

    expires = feed.expires * 1000;
    message.textContent = "seere " + version;
    for (const option of options) {
      const { file, sha256 } = assets[option.dataset.target];
      const link = option.querySelector("a");
      link.href = "https://github.com/tokyo-rights-service/seere/releases/download/v" + version + "/" + file;
      link.download = file;
      link.dataset.digest = sha256;
    }
    checkExpiry();
    recommend();
  }

  async function refresh(selection) {
    const current = ++generation;
    state("loading");
    const request = new AbortController();
    const timeout = setTimeout(() => request.abort(), 10000);
    try {
      const response = await fetch("/updates/stable.json", {
        cache: "no-store", redirect: "error", signal: request.signal,
      });
      const feed = response.ok ? await response.json() : null;
      if (current !== generation) return;
      if (!feed) return state("error");
      show(feed);
      if (!selection || !expires) return;
      const { link, href, digest } = selection;
      link.focus({ preventScroll: true });
      if (link.href === href && link.dataset.digest === digest) {
        window.location.assign(href);
      } else {
        const prompt = {
          ja: "配布内容が変わりました。もう一度選んでください。",
          en: "Downloads have changed. Please choose again.",
          ko: "배포 파일이 변경되었습니다. 다시 선택해 주세요.",
          "zh-CN": "下载内容已更新，请重新选择。",
        };
        message.textContent += " · " + (prompt[document.documentElement.lang] || prompt.en);
      }
    } catch {
      if (current === generation) state("error");
    } finally {
      clearTimeout(timeout);
    }
  }

  section.addEventListener("click", event => {
    const link = event.target.closest("a[href]");
    if (!link) return;
    event.preventDefault();
    if (Date.now() >= expires) return state("error");
    // A tab may have stayed open across a release or distribution pause.
    refresh({ link, href: link.href, digest: link.dataset.digest });
  });
  retry.addEventListener("click", () => refresh());
  window.addEventListener("pageshow", event => {
    if (event.persisted) refresh();
  });
  refresh();
})();
