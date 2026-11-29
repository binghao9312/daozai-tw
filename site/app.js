(() => {
  const REPO = 'binghao9312/daozai-tw';
  const FALLBACK = {
    tag: 'v0.6.78',
    date: '2026-11-29',
    setup: {
      name: 'Daozai-Setup-v0.6.78-x64.exe',
      size: 10124553,
      url: 'https://github.com/binghao9312/daozai-tw/releases/download/v0.6.78/Daozai-Setup-v0.6.78-x64.exe',
    },
    zip: {
      name: 'Daozai-v0.6.78-windows-x64.zip',
      size: 13595393,
      url: 'https://github.com/binghao9312/daozai-tw/releases/download/v0.6.78/Daozai-v0.6.78-windows-x64.zip',
    },
    sums: 'https://github.com/binghao9312/daozai-tw/releases/download/v0.6.78/SHA256SUMS.txt',
  };

  const formatMB = (bytes) => `${(bytes / (1024 * 1024)).toFixed(1)} MB`;

  function applyRelease(info) {
    document.querySelectorAll('[data-release-tag]').forEach((el) => {
      el.textContent = info.tag;
    });
    document.querySelectorAll('[data-release-date]').forEach((el) => {
      el.textContent = info.date;
    });
    const setupSize = formatMB(info.setup.size);
    const zipSize = formatMB(info.zip.size);

    const heroSetup = document.getElementById('hero-download-setup');
    const heroZip = document.getElementById('hero-download-zip');
    const dlSetup = document.getElementById('dl-btn-setup');
    const dlZip = document.getElementById('dl-btn-zip');
    const dlSums = document.getElementById('dl-btn-sums');
    const shaCmd = document.getElementById('sha-cmd');

    if (heroSetup) heroSetup.href = info.setup.url;
    if (heroZip) heroZip.href = info.zip.url;
    if (dlSetup) dlSetup.href = info.setup.url;
    if (dlZip) dlZip.href = info.zip.url;
    if (dlSums) dlSums.href = info.sums;
    if (shaCmd) shaCmd.textContent = `Get-FileHash -Algorithm SHA256 .\\${info.setup.name}`;

    document.querySelectorAll('[data-setup-meta]').forEach((el) => {
      el.textContent = `${info.tag} · ${setupSize}`;
    });
    document.querySelectorAll('[data-setup-size]').forEach((el) => {
      el.textContent = setupSize;
    });
    document.querySelectorAll('[data-zip-size]').forEach((el) => {
      el.textContent = zipSize;
    });
    document.querySelectorAll('[data-setup-name]').forEach((el) => {
      el.textContent = info.setup.name;
    });
    document.querySelectorAll('[data-zip-name]').forEach((el) => {
      el.textContent = info.zip.name;
    });
  }

  async function syncLatestRelease() {
    applyRelease(FALLBACK);
    try {
      const res = await fetch(`https://api.github.com/repos/${REPO}/releases/latest`, {
        headers: { Accept: 'application/vnd.github+json' },
      });
      if (!res.ok) return;
      const data = await res.json();
      if (!data || !Array.isArray(data.assets) || !data.tag_name) return;

      const setup = data.assets.find((a) => /Daozai-Setup-.*\.exe$/i.test(a.name));
      const zip = data.assets.find((a) => /Daozai-.*windows-x64\.zip$/i.test(a.name));
      const sums = data.assets.find((a) => /SHA256SUMS\.txt$/i.test(a.name));
      if (!setup || !zip) return;

      const published = data.published_at ? String(data.published_at).slice(0, 10) : FALLBACK.date;
      applyRelease({
        tag: data.tag_name,
        date: published,
        setup: { name: setup.name, size: setup.size, url: setup.browser_download_url },
        zip: { name: zip.name, size: zip.size, url: zip.browser_download_url },
        sums: sums ? sums.browser_download_url : data.html_url,
      });
    } catch (_) {
      // 離線或 API 限流時靜默沿用內建最新版本資料
    }
  }

  // ---- 1. Hero 外觀與液態玻璃切換器 ----
  const SKINS = {
    'lg-light': {
      src: 'assets/screens/lg-light.webp',
      mode: 'mode-full',
      wallpaper: 'light-grid',
      darkCaption: false,
      title: '液態玻璃・淺色',
      desc: 'Direct3D 12 WGSL 即時折射、RGB 色散與 1.9 倍進度條放大鏡',
    },
    'lg-dark': {
      src: 'assets/screens/lg-dark.webp',
      mode: 'mode-full',
      wallpaper: 'dark-aurora',
      darkCaption: true,
      title: '液態玻璃・深色極光',
      desc: '背景變暗時自動切換深色折射與亮白前景，懸浮膠囊四邊皆帶色散光澤',
    },
    classic: {
      src: 'assets/screens/skin-classic.webp',
      mode: 'mode-full',
      wallpaper: 'classic',
      darkCaption: false,
      title: '經典黑',
      desc: '純黑深邃島體，與螢幕頂部自然融合、資源佔用最低',
    },
    cream: {
      src: 'assets/screens/skin-cream.webp',
      mode: 'mode-full',
      wallpaper: 'cream',
      darkCaption: false,
      title: '奶油',
      desc: '溫潤柔和的暖白質感，搭配淺色桌面乾淨舒心',
    },
    'glass-light': {
      src: 'assets/screens/skin-glass-light.webp',
      mode: 'mode-full',
      wallpaper: 'glass-light',
      darkCaption: false,
      title: '毛玻璃・淺',
      desc: '細緻霧面半透明層次，保留桌面通透色彩',
    },
    fluid: {
      src: 'assets/screens/skin-fluid.webp',
      mode: 'mode-full',
      wallpaper: 'fluid',
      darkCaption: true,
      title: '懸浮雲',
      desc: '自動擷取專輯封面色調，柔和光暈跟隨滑鼠游標流動',
    },
    pill: {
      src: 'assets/screens/skin-pill.webp',
      mode: 'mode-full',
      wallpaper: 'pill',
      darkCaption: false,
      title: '膠囊形態',
      desc: '懸浮在螢幕邊緣下方，所有皮膚皆可自由切換瀏海或膠囊',
    },
  };

  const heroStage = document.getElementById('hero-stage');
  const heroImg = document.getElementById('hero-stage-img');
  const heroCaption = document.getElementById('hero-stage-caption');

  document.querySelectorAll('.skin-tab').forEach((btn) => {
    btn.addEventListener('click', () => {
      const cfg = SKINS[btn.dataset.skin];
      if (!cfg || !heroStage || !heroImg || !heroCaption) return;
      document.querySelectorAll('.skin-tab').forEach((b) => {
        const active = b === btn;
        b.classList.toggle('is-active', active);
        b.setAttribute('aria-selected', String(active));
      });
      heroImg.style.opacity = '0.25';
      const apply = () => {
        heroStage.className = `hero-stage ${cfg.mode}${cfg.darkCaption ? ' is-dark-caption' : ''}`;
        heroStage.dataset.wallpaper = cfg.wallpaper;
        heroImg.src = cfg.src;
        heroImg.alt = `島仔外觀預覽：${cfg.title}`;
        heroCaption.innerHTML = `<strong>${cfg.title}</strong><span>${cfg.desc}</span>`;
        requestAnimationFrame(() => {
          heroImg.style.opacity = '1';
        });
      };
      setTimeout(apply, 90);
    });
  });

  // ---- 2. Bento 卡片內建雙圖切換（天氣／信箱） ----
  document.querySelectorAll('[data-card-switch]').forEach((group) => {
    const targetId = `card-img-${group.dataset.cardSwitch}`;
    const img = document.getElementById(targetId);
    if (!img) return;
    group.querySelectorAll('button').forEach((btn) => {
      btn.addEventListener('click', () => {
        group.querySelectorAll('button').forEach((b) => b.classList.toggle('is-active', b === btn));
        img.src = btn.dataset.src;
      });
    });
  });

  // ---- 3. 液態玻璃 3 步驟真實安裝預覽 ----
  const INSTALL_STEPS = {
    1: {
      src: 'assets/screens/install-1-market.webp',
      title: '島仔設定 — 外掛市集',
      alt: '在島仔外掛市集挑選並安裝液態玻璃',
    },
    2: {
      src: 'assets/screens/install-2-permission.webp',
      title: '島仔設定 — 材質權限確認',
      alt: '首次啟用液態玻璃時彈出螢幕讀取授權確認',
    },
    3: {
      src: 'assets/screens/install-3-sliders.webp',
      title: '島仔設定 — 外觀 › 材質',
      alt: '在外觀設定中自由調整液態玻璃 7 項光學參數',
    },
  };

  const installImg = document.getElementById('install-preview-img');
  const installTitle = document.getElementById('install-win-title');
  document.querySelectorAll('.install-step').forEach((btn) => {
    btn.addEventListener('click', () => {
      const cfg = INSTALL_STEPS[btn.dataset.install];
      if (!cfg || !installImg || !installTitle) return;
      document.querySelectorAll('.install-step').forEach((b) => {
        const active = b === btn;
        b.classList.toggle('is-active', active);
        b.setAttribute('aria-selected', String(active));
      });
      installImg.src = cfg.src;
      installImg.alt = cfg.alt;
      installTitle.textContent = cfg.title;
    });
  });

  // ---- 4. 12 組真實小夥伴動態表情 ----
  const PET_FILES = [
    '00-wink.png',
    '01-smug.png',
    '02-blush.png',
    '03-delighted.png',
    '04-side-glance.png',
    '05-praised.png',
    '06-heart.png',
    '07-giggle.png',
    '08-shy-peek.png',
    '09-scan.png',
    '10-peek.png',
    '11-search.png',
  ];

  const petGrid = document.getElementById('pet-grid');
  if (petGrid) {
    // 以 2x Canvas 繪製深灰膠囊底色與真實動態精靈幀，確保在各種瀏覽器深色模式下絕不反白。
    const CW = 220;
    const CH = 128;
    const drawRoundedPill = (ctx) => {
      const r = CH / 2;
      ctx.beginPath();
      ctx.moveTo(r, 1);
      ctx.lineTo(CW - r, 1);
      ctx.arc(CW - r, r, r - 1, -Math.PI / 2, Math.PI / 2);
      ctx.lineTo(r, CH - 1);
      ctx.arc(r, r, r - 1, Math.PI / 2, (Math.PI * 3) / 2);
      ctx.closePath();
    };

    const items = PET_FILES.map((file, idx) => {
      const canvas = document.createElement('canvas');
      canvas.className = 'pet-canvas';
      canvas.width = CW;
      canvas.height = CH;
      canvas.setAttribute('role', 'img');
      canvas.setAttribute('aria-label', `島仔動態表情 ${idx + 1}`);
      petGrid.appendChild(canvas);

      const img = new Image();
      img.src = `assets/pet/expressions/${file}`;
      const ctx = canvas.getContext('2d');
      const item = { canvas, ctx, img, idx, loaded: false };
      img.onload = () => {
        item.loaded = true;
        renderPet(item, (idx * 2) % 16);
      };
      renderPet(item, 0);
      return item;
    });

    function renderPet(item, frame) {
      const { ctx, img } = item;
      ctx.clearRect(0, 0, CW, CH);
      drawRoundedPill(ctx);
      const grad = ctx.createLinearGradient(0, 0, 0, CH);
      grad.addColorStop(0, '#444854');
      grad.addColorStop(1, '#31343e');
      ctx.fillStyle = grad;
      ctx.fill();
      ctx.lineWidth = 2;
      ctx.strokeStyle = 'rgba(255, 255, 255, 0.14)';
      ctx.stroke();

      if (item.loaded && img.naturalWidth > 0) {
        const fw = img.naturalWidth;
        const fh = img.naturalHeight / 16;
        const dw = 176;
        const dh = dw * (fh / fw);
        const dx = (CW - dw) / 2;
        const dy = (CH - dh) / 2;
        ctx.drawImage(img, 0, frame * fh, fw, fh, dx, dy, dw, dh);
      }
    }

    const reducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    if (!reducedMotion) {
      let tick = 0;
      setInterval(() => {
        tick++;
        items.forEach((item) => {
          if (item.loaded) {
            renderPet(item, (tick + item.idx * 2) % 16);
          }
        });
      }, 135);
    }
  }

  // ---- 5. 複製 SHA-256 指令 ----
  const copyBtn = document.getElementById('copy-sha-btn');
  const shaCmd = document.getElementById('sha-cmd');
  if (copyBtn && shaCmd) {
    copyBtn.addEventListener('click', async () => {
      try {
        await navigator.clipboard.writeText(shaCmd.textContent || '');
        const old = copyBtn.textContent;
        copyBtn.textContent = '已複製 ✓';
        setTimeout(() => {
          copyBtn.textContent = old;
        }, 1800);
      } catch (_) {
        copyBtn.textContent = '請手動複製';
      }
    });
  }

  // ---- 6. 捲動淡入 ----
  const reveals = document.querySelectorAll('.reveal');
  if ('IntersectionObserver' in window) {
    const io = new IntersectionObserver(
      (entries) => {
        entries.forEach((entry) => {
          if (entry.isIntersecting) {
            entry.target.classList.add('is-visible');
            io.unobserve(entry.target);
          }
        });
      },
      { threshold: 0.08, rootMargin: '0px 0px -40px 0px' },
    );
    reveals.forEach((el) => io.observe(el));
  } else {
    reveals.forEach((el) => el.classList.add('is-visible'));
  }

  syncLatestRelease();
})();
