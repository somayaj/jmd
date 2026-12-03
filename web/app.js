const $ = (id) => document.getElementById(id);

function formatBytes(n) {
  if (n >= 1024 * 1024) return `${(n / (1024 * 1024)).toFixed(2)} MiB`;
  if (n >= 1024) return `${(n / 1024).toFixed(1)} KiB`;
  return `${n} B`;
}

function formatSignedBytes(n) {
  const sign = n >= 0 ? "+" : "−";
  return sign + formatBytes(Math.abs(n));
}

function formatSigned(n) {
  return n >= 0 ? `+${n}` : `${n}`;
}

function shortClass(name) {
  const mod = name.indexOf(" (");
  return mod > 0 ? name.slice(0, mod) : name;
}

function renderFrame(frame) {
  const { report, tick, error } = frame;
  $("meta-tick").textContent = tick ?? "—";
  $("meta-pid").textContent = report.pid ?? "—";

  if (error) {
    $("error-banner").textContent = error;
    $("error-banner").classList.remove("hidden");
    $("live-dot").className = "dot error";
    $("live-label").textContent = "Sample error";
  } else {
    $("error-banner").classList.add("hidden");
    $("live-dot").className = "dot live";
    $("live-label").textContent = "Live";
  }

  const when = report.sampled_at
    ? new Date(report.sampled_at).toLocaleString()
    : "—";
  $("headline").textContent = formatBytes(report.total_bytes);
  $("subline").textContent = `${report.total_instances.toLocaleString()} live instances · ${when}`;

  const chart = $("hotspot-chart");
  chart.innerHTML = "";
  const maxBytes = report.top_by_bytes[0]?.bytes ?? 1;

  for (const row of report.top_by_bytes) {
    const wrap = document.createElement("div");
    wrap.className = "bar-row";

    const label = document.createElement("div");
    label.className = "bar-label";
    label.title = row.class_name;
    label.textContent = shortClass(row.class_name);

    const meta = document.createElement("div");
    meta.className = "bar-meta";
    meta.textContent = formatBytes(row.bytes);

    const pct = document.createElement("div");
    pct.className = "bar-pct";
    pct.textContent = `${row.pct_of_heap.toFixed(1)}%`;

    const track = document.createElement("div");
    track.className = "bar-track";
    const fill = document.createElement("div");
    fill.className = "bar-fill";
    fill.style.width = `${(row.bytes / maxBytes) * 100}%`;
    track.appendChild(fill);

    wrap.append(label, meta, pct, track);
    chart.appendChild(wrap);
  }

  const tbody = $("growers-table").querySelector("tbody");
  tbody.innerHTML = "";
  const growers = report.growers ?? [];
  $("growers-empty").classList.toggle("hidden", growers.length > 0);

  for (const g of growers) {
    const tr = document.createElement("tr");
    const dClass = g.delta_bytes >= 0 ? "delta-pos" : "delta-neg";
  tr.innerHTML = `
      <td class="class-cell" title="${escapeHtml(g.class_name)}">${escapeHtml(shortClass(g.class_name))}</td>
      <td class="num ${dClass}">${formatSignedBytes(g.delta_bytes)}</td>
      <td class="num">${formatSigned(g.delta_instances)}</td>
      <td class="num">${formatBytes(g.bytes_now)}</td>
    `;
    tbody.appendChild(tr);
  }
}

function escapeHtml(s) {
  return s
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

async function loadMeta() {
  const res = await fetch("/api/meta");
  const meta = await res.json();
  $("meta-top").textContent = meta.top ?? "—";
  $("meta-pid").textContent = meta.pid ?? "—";
}

async function loadJvms() {
  const list = $("jvm-list");
  list.innerHTML = '<li class="empty">Loading…</li>';
  try {
    const res = await fetch("/api/processes");
    const procs = await res.json();
    const metaRes = await fetch("/api/meta");
    const { pid: activePid } = await metaRes.json();

    list.innerHTML = "";
    for (const p of procs) {
      const li = document.createElement("li");
      if (p.pid === activePid) li.className = "active";
      li.innerHTML = `<span class="pid">${p.pid}</span> <span class="main">${escapeHtml(p.main_class)}</span>`;
      list.appendChild(li);
    }
    if (procs.length === 0) {
      list.innerHTML = '<li class="empty">No JVMs found</li>';
    }
  } catch {
    list.innerHTML = '<li class="empty">Could not list JVMs</li>';
  }
}

async function loadSnapshot() {
  const res = await fetch("/api/snapshot");
  const data = await res.json();
  if (data.report) renderFrame(data);
}

function connectStream() {
  const es = new EventSource("/api/stream");

  es.addEventListener("hotspot", (ev) => {
    try {
      renderFrame(JSON.parse(ev.data));
    } catch (e) {
      console.error(e);
    }
  });

  es.onerror = () => {
    $("live-dot").className = "dot idle";
    $("live-label").textContent = "Reconnecting…";
  };

  es.onopen = () => {
    $("live-dot").className = "dot live";
    $("live-label").textContent = "Live";
  };
}

$("refresh-jvms").addEventListener("click", loadJvms);

loadMeta();
loadJvms();
loadSnapshot();
connectStream();