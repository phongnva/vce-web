const I18N = {
  vi: {
    nav_exams: "Danh sách đề",
    nav_history: "Lịch sử & Phiên lưu",
    nav_options: "Tùy chọn",
    exam_list_title: "Danh sách đề thi",
    exam_list_desc: "Tải lên gói đề .vcex/.json hoặc quét thư mục trên máy chủ.",
    btn_upload: "+ Thêm đề (.vcex / .json)",
    btn_rescan: "Quét lại thư mục",
    col_title: "Tiêu đề",
    col_number: "Mã đề",
    col_type: "Loại",
    col_questions: "Số câu",
    col_time: "Thời gian",
    col_pass: "Điểm đạt",
    col_file: "Tệp",
    col_actions: "Thao tác",
    btn_mark: "Đánh dấu (Alt+M)",
  },
  en: {
    nav_exams: "Exam List",
    nav_history: "History & Sessions",
    nav_options: "Options",
    exam_list_title: "Available Exams",
    exam_list_desc: "Upload .vcex/.json packages or scan the server library.",
    btn_upload: "+ Add Exam (.vcex / .json)",
    btn_rescan: "Rescan Folder",
    col_title: "Title",
    col_number: "Exam #",
    col_type: "Type",
    col_questions: "Questions",
    col_time: "Time",
    col_pass: "Passing",
    col_file: "File",
    col_actions: "Actions",
    btn_mark: "Mark (Alt+M)",
  },
  de: { nav_exams: "Prüfungsliste", nav_history: "Verlauf & Sitzungen", nav_options: "Optionen", exam_list_title: "Prüfungen", btn_upload: "+ Prüfung hinzufügen", btn_rescan: "Ordner scannen" },
  fr: { nav_exams: "Liste d'examens", nav_history: "Historique & Sessions", nav_options: "Options", exam_list_title: "Examens", btn_upload: "+ Ajouter examen", btn_rescan: "Analyser dossier" },
  ru: { nav_exams: "Список экзаменов", nav_history: "История и сессии", nav_options: "Настройки", exam_list_title: "Экзамены", btn_upload: "+ Добавить экзамен", btn_rescan: "Сканировать" },
};

const state = {
  exams: [],
  options: null,
  adminToken: sessionStorage.getItem("vce_admin_token") || "",
  adminProtected: false,
  adminAuthorized: true,
  pendingStartExamId: null,
  exam: null, // { exam_id, exam_title, exam_number, exam_hash, passing_score, time_limit_sec, timer_on, training_mode, candidate_name, sections, case_studies, questions, answers, markedIds, currentIndex, elapsedSec, savedSessionId, paused }
  timerHandle: null,
  lastReport: null,
};

const $ = (id) => document.getElementById(id);

function esc(str) {
  return String(str ?? "")
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")
    .replaceAll("'", "&#39;");
}

function toast(msg) {
  const el = $("toast");
  el.textContent = msg;
  el.classList.remove("hidden");
  clearTimeout(el._t);
  el._t = setTimeout(() => el.classList.add("hidden"), 2800);
}

async function api(path, opts = {}) {
  const headers = new Headers(opts.headers || {});
  if (state.adminToken) headers.set("X-Admin-Token", state.adminToken);
  const res = await fetch(path, { ...opts, headers });
  if (!res.ok) {
    let errText = `HTTP ${res.status}`;
    try {
      const data = await res.json();
      if (data.error) errText = data.error;
    } catch {}
    throw new Error(errText);
  }
  const ct = res.headers.get("content-type") || "";
  if (res.status === 204) return null;
  if (ct.includes("application/json")) return res.json();
  return res.text();
}

function showView(viewId) {
  for (const id of ["view-manager", "view-exam", "view-report", "view-history", "view-options"]) {
    $(id).classList.toggle("hidden", id !== viewId);
  }
  $("main-nav").classList.toggle("hidden", viewId === "view-exam");
}

function applyAppearance() {
  if (!state.options) return;
  document.body.className = `theme-${state.options.color_scheme || "classic"}`;
  document.documentElement.style.setProperty("--q-font-size", `${state.options.font_size_px || 16}px`);
  $("font-slider").value = state.options.font_size_px || 16;
  const lang = state.options.language || "vi";
  $("quick-lang").value = I18N[lang] ? lang : "en";
  const dict = { ...I18N.en, ...(I18N[lang] || {}), ...(state.options.custom_translations?.[lang] || {}) };
  document.querySelectorAll("[data-i18n]").forEach((el) => {
    const key = el.getAttribute("data-i18n");
    if (dict[key]) el.textContent = dict[key];
  });
}

async function refreshAdminStatus() {
  const st = await api("/api/admin/status");
  state.adminProtected = st.protected;
  state.adminAuthorized = st.authorized;
  $("btn-admin-lock").textContent = !st.protected ? "🔓 Admin" : st.authorized ? "🔓 Admin (Unlocked)" : "🔒 Unlock Admin";
}

async function loadInitial() {
  try {
    state.options = await api("/api/settings");
    applyAppearance();
    await refreshAdminStatus();
    await loadExams();
    await checkSavedBanner();
  } catch (e) {
    toast(e.message);
  }
}

async function checkSavedBanner() {
  try {
    const sessions = await api("/api/sessions");
    if (sessions.length > 0) {
      $("saved-banner-text").textContent = `You have ${sessions.length} saved exam session(s) ready to resume.`;
      $("saved-banner").classList.remove("hidden");
    } else {
      $("saved-banner").classList.add("hidden");
    }
  } catch {}
}

async function loadExams() {
  state.exams = await api("/api/exams");
  const hideFile = state.options?.hide_filename_column && !state.adminAuthorized;
  $("th-filename").classList.toggle("hidden", hideFile);
  const tbody = $("exam-tbody");
  tbody.innerHTML = "";
  for (const ex of state.exams) {
    const tr = document.createElement("tr");
    tr.innerHTML = `
      <td><strong>${esc(ex.title)}</strong></td>
      <td>${esc(ex.exam_number)}</td>
      <td>${esc(ex.exam_type)}</td>
      <td>${ex.questions_count}</td>
      <td>${ex.time_limit_minutes}m</td>
      <td>${ex.passing_score}</td>
      <td class="${hideFile ? "hidden" : ""}"><code>${esc(ex.file_path)}</code></td>
      <td class="toolbar">
        <button class="btn btn-primary btn-sm" data-act="start" data-id="${ex.id}">Start</button>
        <button class="btn btn-secondary btn-sm" data-act="props" data-id="${ex.id}">Props</button>
        <button class="btn btn-secondary btn-sm" data-act="rename" data-id="${ex.id}">Rename</button>
        <button class="btn btn-danger btn-sm" data-act="del" data-id="${ex.id}">Del</button>
      </td>`;
    tbody.appendChild(tr);
  }
}

async function openStartModal(examId) {
  try {
    const details = await api(`/api/exams/${examId}/details`);
    state.pendingStartExamId = examId;
    const rec = details.record;
    $("start-exam-name").textContent = `${rec.title} (${rec.questions_count} questions, ${rec.time_limit_minutes} min)`;
    $("start-minutes").value = rec.time_limit_minutes;
    $("start-count").max = rec.questions_count;
    $("start-count").value = Math.min(5, rec.questions_count);
    $("start-range-b").max = rec.questions_count;
    $("start-range-b").value = rec.questions_count;
    $("start-candidate").value = state.options.default_candidate_name || "Candidate";
    $("start-candidate").disabled = state.options.reset_candidate_name_each_exam && !state.adminAuthorized;

    const secBox = $("start-sections-box");
    secBox.innerHTML = details.sections
      .map((s) => `<label><input type="checkbox" class="start-sec-chk" value="${esc(s.id)}" checked /> ${esc(s.title)}</label>`)
      .join("");

    const disableMode = state.options.disable_select_exam_mode && !state.adminAuthorized;
    document.querySelectorAll('input[name="exam-mode"]').forEach((r) => {
      if (r.value !== "all") r.disabled = disableMode || rec.exam_type === "case_study";
    });
    const disableTimer = state.options.disable_timer_override && !state.adminAuthorized;
    $("start-timer-on").disabled = disableTimer;
    $("start-minutes").disabled = disableTimer;
    $("modal-start").classList.remove("hidden");
  } catch (e) {
    toast(e.message);
  }
}

async function confirmStartExam() {
  const examId = state.pendingStartExamId;
  const modeVal = document.querySelector('input[name="exam-mode"]:checked').value;
  let mode = { mode: "all" };
  if (modeVal === "sections") {
    const ids = [...document.querySelectorAll(".start-sec-chk:checked")].map((c) => c.value);
    if (ids.length === 0) return toast("Select at least one section");
    mode = { mode: "selected_sections", section_ids: ids };
  } else if (modeVal === "count") {
    mode = { mode: "random_count", count: Number($("start-count").value) || 1 };
  } else if (modeVal === "range") {
    mode = { mode: "question_range", start: Number($("start-range-a").value) || 1, end: Number($("start-range-b").value) || 1 };
  } else if (modeVal === "incorrect") {
    mode = { mode: "incorrect_at_least", min_wrong_count: Number($("start-wrong").value) || 1 };
  }

  try {
    const resp = await api("/api/sessions/start", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        exam_id: examId,
        options: {
          candidate_name: $("start-candidate").value.trim() || "Candidate",
          mode,
          training_mode: $("start-training").checked,
          randomize_questions: state.options.randomize_questions,
          randomize_choices: state.options.randomize_choices,
          timer_on: $("start-timer-on").checked,
          custom_time_limit_minutes: Number($("start-minutes").value) || null,
        },
      }),
    });
    $("modal-start").classList.add("hidden");
    beginExamRunner({
      ...resp,
      answers: {},
      markedIds: new Set(),
      currentIndex: 0,
      elapsedSec: 0,
      savedSessionId: null,
      paused: false,
      activeCaseTab: "question",
    });
  } catch (e) {
    toast(e.message);
  }
}

function beginExamRunner(examState) {
  state.exam = examState;
  clearInterval(state.timerHandle);
  showView("view-exam");
  $("saved-banner").classList.add("hidden");
  $("hud-exam-title").textContent = examState.exam_title;
  $("hud-mode-badge").textContent = examState.training_mode ? "Training Mode" : "Exam Mode";

  const opts = state.options;
  $("btn-prev").classList.toggle("hidden", !opts.enable_previous_and_review);
  $("btn-review").classList.toggle("hidden", !opts.enable_previous_and_review);
  $("btn-show-answer").classList.toggle("hidden", !opts.enable_show_answer);
  $("btn-pause").classList.toggle("hidden", !opts.enable_pause);
  $("btn-calc").classList.toggle("hidden", !opts.enable_calculator);

  if (examState.timer_on) {
    state.timerHandle = setInterval(() => {
      if (!state.exam || state.exam.paused) return;
      state.exam.elapsedSec += 1;
      updateTimerDisplay();
      if (state.exam.time_limit_sec > 0 && state.exam.elapsedSec >= state.exam.time_limit_sec) {
        toast("Time expired! Submitting exam...");
        finishExam();
      }
    }, 1000);
  }
  updateTimerDisplay();
  renderCurrentQuestion();
}

function updateTimerDisplay() {
  if (!state.exam) return;
  if (!state.exam.timer_on) {
    $("hud-timer").textContent = "∞";
    return;
  }
  const rem = Math.max(0, state.exam.time_limit_sec - state.exam.elapsedSec);
  const m = String(Math.floor(rem / 60)).padStart(2, "0");
  const s = String(rem % 60).padStart(2, "0");
  $("hud-timer").textContent = `${m}:${s}`;
}

function currentQuestion() {
  return state.exam.questions[state.exam.currentIndex];
}

function renderCurrentQuestion() {
  const ex = state.exam;
  const q = currentQuestion();
  const qNumLabel = state.options.hide_real_exam_and_question_number && !state.adminAuthorized ? `#` : `${ex.currentIndex + 1}`;
  $("hud-progress").textContent = `Question ${qNumLabel} / ${ex.questions.length}`;
  $("chk-mark").checked = ex.markedIds.has(q.id);
  $("btn-prev").disabled = ex.currentIndex === 0;
  $("btn-next").textContent = ex.currentIndex === ex.questions.length - 1 ? "Finish ✓" : "Next →";
  $("btn-exhibit").classList.toggle("hidden", !q.exhibits || q.exhibits.length === 0);
  $("feedback-box").classList.add("hidden");

  // Case Study bar
  const cs = ex.case_studies.find((c) => c.id === q.case_study_id);
  $("case-study-bar").classList.toggle("hidden", !cs);
  if (cs) {
    setCaseTab(ex.activeCaseTab || "question", cs);
  } else {
    $("cs-panel").classList.add("hidden");
    $("question-panel").classList.remove("hidden");
  }

  const inst = $("question-instructions");
  if (q.instructions) {
    inst.textContent = q.instructions;
    inst.classList.remove("hidden");
  } else {
    inst.classList.add("hidden");
  }
  $("question-prompt").innerHTML = q.prompt_html;
  renderQuestionKind(q, $("question-interactive"));
}

function setCaseTab(tab, cs) {
  state.exam.activeCaseTab = tab;
  $("tab-cs-question").classList.toggle("active", tab === "question");
  $("tab-cs-scenario").classList.toggle("active", tab === "scenario");
  $("tab-cs-exhibits").classList.toggle("active", tab === "exhibits");
  $("question-panel").classList.toggle("hidden", tab !== "question");
  const panel = $("cs-panel");
  panel.classList.toggle("hidden", tab === "question");
  if (tab === "scenario") {
    panel.innerHTML = `<h3>${esc(cs.title)}</h3>` + cs.pages.map((p) => `<div class="pane-box" style="margin-bottom:10px"><h4>${esc(p.title)}</h4>${p.body_html}</div>`).join("");
  } else if (tab === "exhibits") {
    panel.innerHTML = cs.exhibits.map((exh) => renderExhibitHtml(exh, state.exam.exam_id)).join("") || "<p>No exhibits.</p>";
  }
}

function renderExhibitHtml(exh, examId) {
  const img = exh.image_asset ? `<img src="/api/exams/${examId}/assets/${encodeURIComponent(exh.image_asset)}" style="max-width:100%;border:1px solid var(--border);border-radius:8px" />` : "";
  return `<div style="margin-bottom:14px"><h4>${esc(exh.title)}</h4>${img}<p class="muted">${esc(exh.caption || "")}</p></div>`;
}

function renderQuestionKind(q, container) {
  const ex = state.exam;
  const k = q.kind;
  const ans = ex.answers[q.id];
  container.innerHTML = "";

  if (k.type === "multiple_choice") {
    const selected = new Set(ans?.selected_ids || []);
    const wrap = document.createElement("div");
    wrap.className = "choice-list";
    k.choices.forEach((ch, idx) => {
      const letter = String.fromCharCode(65 + idx);
      const row = document.createElement("label");
      row.className = `choice-item ${selected.has(ch.id) ? "selected" : ""}`;
      row.innerHTML = `
        <input type="${k.multi_select ? "checkbox" : "radio"}" name="mc-${esc(q.id)}" ${selected.has(ch.id) ? "checked" : ""} />
        <span class="choice-letter">${letter}.</span>
        <div>${ch.text_html}</div>`;
      row.querySelector("input").addEventListener("change", (ev) => {
        if (k.multi_select) {
          if (ev.target.checked) {
            if (k.max_selections && selected.size >= k.max_selections) {
              ev.target.checked = false;
              return toast(`Maximum ${k.max_selections} selection(s) allowed.`);
            }
            selected.add(ch.id);
          } else {
            selected.delete(ch.id);
          }
        } else {
          selected.clear();
          selected.add(ch.id);
        }
        ex.answers[q.id] = { type: "multiple_choice", selected_ids: [...selected] };
        renderQuestionKind(q, container);
      });
      wrap.appendChild(row);
    });
    container.appendChild(wrap);
  } else if (k.type === "fill_in_the_blank") {
    const inp = document.createElement("input");
    inp.className = "fib-input";
    inp.placeholder = "Type your answer here...";
    inp.value = ans?.text || "";
    inp.addEventListener("input", () => {
      ex.answers[q.id] = { type: "fill_in_the_blank", text: inp.value };
    });
    container.appendChild(inp);
  } else if (k.type === "select_and_place") {
    const placements = { ...(ans?.placements || {}) };
    const wrap = document.createElement("div");
    wrap.className = "graphic-wrap";
    const stage = document.createElement("div");
    stage.className = "svg-stage";
    const bgUrl = `/api/exams/${ex.exam_id}/assets/${encodeURIComponent(k.background_asset)}`;
    let selectedChip = null;

    const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    svg.setAttribute("viewBox", `0 0 ${k.width} ${k.height}`);
    svg.setAttribute("width", String(k.width));
    svg.style.maxWidth = "100%";
    svg.style.height = "auto";
    svg.innerHTML = `<image href="${bgUrl}" x="0" y="0" width="${k.width}" height="${k.height}" />`;

    for (const dz of k.dropzones) {
      const assignedId = placements[dz.id];
      const assignedItem = k.draggables.find((d) => d.id === assignedId);
      const g = document.createElementNS("http://www.w3.org/2000/svg", "g");
      g.setAttribute("class", "dropzone-el");
      g.innerHTML = `
        <rect x="${dz.x}" y="${dz.y}" width="${dz.w}" height="${dz.h}" rx="6"
          fill="${assignedItem ? "#dbeafe" : "rgba(255,255,255,0.85)"}"
          stroke="${assignedItem ? "#1d4ed8" : "#64748b"}" stroke-width="2" stroke-dasharray="${assignedItem ? "none" : "5 3"}" />
        <text x="${dz.x + dz.w / 2}" y="${dz.y + dz.h / 2 + 5}" text-anchor="middle" font-size="13" font-weight="600" fill="#0f172a">
          ${esc(assignedItem ? assignedItem.label : dz.label || "Drop here")}
        </text>`;
      g.addEventListener("dragover", (e) => e.preventDefault());
      g.addEventListener("drop", (e) => {
        e.preventDefault();
        const did = e.dataTransfer.getData("text/plain");
        if (did) {
          placements[dz.id] = did;
          ex.answers[q.id] = { type: "select_and_place", placements };
          renderQuestionKind(q, container);
        }
      });
      g.addEventListener("click", () => {
        if (selectedChip) {
          placements[dz.id] = selectedChip;
          selectedChip = null;
        } else {
          delete placements[dz.id];
        }
        ex.answers[q.id] = { type: "select_and_place", placements };
        renderQuestionKind(q, container);
      });
      svg.appendChild(g);
    }
    stage.appendChild(svg);

    const palette = document.createElement("div");
    palette.className = "drag-palette";
    palette.innerHTML = "<small class='muted'>Drag or click chip, then click slot:</small>";
    for (const item of k.draggables) {
      const chip = document.createElement("div");
      chip.className = "drag-chip";
      chip.draggable = true;
      chip.textContent = item.label;
      chip.addEventListener("dragstart", (e) => e.dataTransfer.setData("text/plain", item.id));
      chip.addEventListener("click", () => {
        selectedChip = item.id;
        toast(`Selected "${item.label}" — click a slot`);
      });
      palette.appendChild(chip);
    }
    wrap.append(stage, palette);
    container.appendChild(wrap);
  } else if (k.type === "point_and_shoot") {
    const pt = ans || { type: "point_and_shoot", x: k.default_x, y: k.default_y };
    const stage = document.createElement("div");
    stage.className = "svg-stage";
    const bgUrl = `/api/exams/${ex.exam_id}/assets/${encodeURIComponent(k.background_asset)}`;
    const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    svg.setAttribute("viewBox", `0 0 ${k.width} ${k.height}`);
    svg.setAttribute("width", String(k.width));
    svg.style.maxWidth = "100%";
    svg.style.height = "auto";
    svg.style.cursor = "crosshair";
    svg.innerHTML = `
      <image href="${bgUrl}" x="0" y="0" width="${k.width}" height="${k.height}" />
      <circle cx="${pt.x}" cy="${pt.y}" r="14" fill="rgba(220,38,38,0.22)" stroke="#dc2626" stroke-width="2.5" />
      <circle cx="${pt.x}" cy="${pt.y}" r="4" fill="#dc2626" />
      <line x1="${pt.x - 18}" y1="${pt.y}" x2="${pt.x + 18}" y2="${pt.y}" stroke="#dc2626" stroke-width="1.5" />
      <line x1="${pt.x}" y1="${pt.y - 18}" x2="${pt.x}" y2="${pt.y + 18}" stroke="#dc2626" stroke-width="1.5" />`;
    svg.addEventListener("click", (e) => {
      const rect = svg.getBoundingClientRect();
      const x = ((e.clientX - rect.left) / rect.width) * k.width;
      const y = ((e.clientY - rect.top) / rect.height) * k.height;
      ex.answers[q.id] = { type: "point_and_shoot", x: Math.round(x * 10) / 10, y: Math.round(y * 10) / 10 };
      renderQuestionKind(q, container);
    });
    stage.appendChild(svg);
    container.appendChild(stage);
  } else if (k.type === "hot_area") {
    const selected = new Set(ans?.selected_region_ids || []);
    const stage = document.createElement("div");
    stage.className = "svg-stage";
    const bgUrl = `/api/exams/${ex.exam_id}/assets/${encodeURIComponent(k.background_asset)}`;
    const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    svg.setAttribute("viewBox", `0 0 ${k.width} ${k.height}`);
    svg.setAttribute("width", String(k.width));
    svg.style.maxWidth = "100%";
    svg.style.height = "auto";
    svg.innerHTML = `<image href="${bgUrl}" x="0" y="0" width="${k.width}" height="${k.height}" />`;
    for (const r of k.regions) {
      const rect = document.createElementNS("http://www.w3.org/2000/svg", "rect");
      rect.setAttribute("x", String(r.x));
      rect.setAttribute("y", String(r.y));
      rect.setAttribute("width", String(r.w));
      rect.setAttribute("height", String(r.h));
      rect.setAttribute("rx", "6");
      rect.setAttribute("class", `hot-region ${selected.has(r.id) ? "active" : ""}`);
      rect.addEventListener("click", () => {
        if (selected.has(r.id)) selected.delete(r.id);
        else selected.add(r.id);
        ex.answers[q.id] = { type: "hot_area", selected_region_ids: [...selected] };
        renderQuestionKind(q, container);
      });
      svg.appendChild(rect);
    }
    stage.appendChild(svg);
    container.appendChild(stage);
  } else if (k.type === "create_a_tree") {
    const assignments = JSON.parse(JSON.stringify(ans?.assignments || {}));
    let selectedNodeId = k.nodes.find((n) => n.accepts_items)?.id || null;
    const pane = document.createElement("div");
    pane.className = "dual-pane";
    const left = document.createElement("div");
    left.className = "pane-box";
    const right = document.createElement("div");
    right.className = "pane-box";

    const renderTree = () => {
      left.innerHTML = "<strong>Target Tree</strong><br/><small class='muted'>▲ Locked &nbsp; ■ Target &nbsp; ● Assigned</small>";
      for (const n of k.nodes) {
        const div = document.createElement("div");
        div.className = `tree-node ${n.id === selectedNodeId ? "selected" : ""}`;
        div.style.marginLeft = n.parent_id ? "20px" : "0px";
        const marker = n.accepts_items ? `<span class="node-marker marker-blue">■</span>` : `<span class="node-marker marker-red">▲</span>`;
        div.innerHTML = `${marker} <span>${esc(n.label)}</span>`;
        if (n.accepts_items) {
          div.addEventListener("click", () => {
            selectedNodeId = n.id;
            renderTree();
          });
        }
        left.appendChild(div);
        for (const cid of assignments[n.id] || []) {
          const ch = k.choices.find((c) => c.id === cid);
          const itemDiv = document.createElement("div");
          itemDiv.className = "tree-node";
          itemDiv.style.marginLeft = "42px";
          itemDiv.innerHTML = `<span class="node-marker marker-green">●</span> <span>${esc(ch?.label || cid)}</span> <button class="btn btn-sm" style="margin-left:auto">Remove</button>`;
          itemDiv.querySelector("button").addEventListener("click", () => {
            assignments[n.id] = (assignments[n.id] || []).filter((x) => x !== cid);
            ex.answers[q.id] = { type: "create_a_tree", assignments };
            renderTree();
          });
          left.appendChild(itemDiv);
        }
      }
      right.innerHTML = "<strong>Answer Choices (Click to Move to Selected ■ Node)</strong>";
      const used = new Set(Object.values(assignments).flat());
      for (const ch of k.choices) {
        if (used.has(ch.id)) continue;
        const btn = document.createElement("button");
        btn.className = "list-item-btn";
        btn.textContent = `+ ${ch.label}`;
        btn.addEventListener("click", () => {
          if (!selectedNodeId) return toast("Select a blue ■ target node first");
          const nodeSpec = k.nodes.find((n) => n.id === selectedNodeId);
          const cur = assignments[selectedNodeId] || [];
          if (nodeSpec && cur.length >= nodeSpec.max_items) return toast("Node capacity reached");
          assignments[selectedNodeId] = [...cur, ch.id];
          ex.answers[q.id] = { type: "create_a_tree", assignments };
          renderTree();
        });
        right.appendChild(btn);
      }
    };
    renderTree();
    pane.append(left, right);
    container.appendChild(pane);
  } else if (k.type === "build_list_and_reorder") {
    const ordered = [...(ans?.ordered_ids || [])];
    const pane = document.createElement("div");
    pane.className = "dual-pane";
    const left = document.createElement("div");
    left.className = "pane-box";
    const right = document.createElement("div");
    right.className = "pane-box";

    const sync = () => {
      ex.answers[q.id] = { type: "build_list_and_reorder", ordered_ids: [...ordered] };
      renderQuestionKind(q, container);
    };
    left.innerHTML = "<strong>Answer List (In Order)</strong>";
    ordered.forEach((cid, idx) => {
      const ch = k.choices.find((c) => c.id === cid);
      const row = document.createElement("div");
      row.className = "toolbar";
      row.style.margin = "6px 0";
      row.innerHTML = `<span style="flex:1">${idx + 1}. ${esc(ch?.label || cid)}</span>
        <button class="btn btn-sm" data-m="up">↑</button>
        <button class="btn btn-sm" data-m="dn">↓</button>
        <button class="btn btn-sm btn-danger" data-m="rm">✕</button>`;
      row.querySelector('[data-m="up"]').addEventListener("click", () => {
        if (idx > 0) { [ordered[idx - 1], ordered[idx]] = [ordered[idx], ordered[idx - 1]]; sync(); }
      });
      row.querySelector('[data-m="dn"]').addEventListener("click", () => {
        if (idx < ordered.length - 1) { [ordered[idx + 1], ordered[idx]] = [ordered[idx], ordered[idx + 1]]; sync(); }
      });
      row.querySelector('[data-m="rm"]').addEventListener("click", () => { ordered.splice(idx, 1); sync(); });
      left.appendChild(row);
    });

    right.innerHTML = "<strong>Available Choices</strong>";
    for (const ch of k.choices) {
      if (ordered.includes(ch.id)) continue;
      const btn = document.createElement("button");
      btn.className = "list-item-btn";
      btn.textContent = `← ${ch.label}`;
      btn.addEventListener("click", () => { ordered.push(ch.id); sync(); });
      right.appendChild(btn);
    }
    pane.append(left, right);
    container.appendChild(pane);
  } else if (k.type === "drop_and_connect") {
    const dcState = ans ? JSON.parse(JSON.stringify(ans)) : { type: "drop_and_connect", placed_nodes: {}, links: [] };
    let firstNode = null;
    let secondNode = null;

    const wrap = document.createElement("div");
    wrap.className = "graphic-wrap";
    const stage = document.createElement("div");
    stage.className = "svg-stage";
    const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    svg.setAttribute("viewBox", `0 0 ${k.width} ${k.height}`);
    svg.setAttribute("width", String(k.width));
    svg.style.maxWidth = "100%";
    svg.style.height = "auto";

    const palette = document.createElement("div");
    palette.className = "drag-palette";

    const commit = () => {
      ex.answers[q.id] = dcState;
      draw();
    };

    const draw = () => {
      svg.innerHTML = `<defs><marker id="arrow" markerWidth="10" markerHeight="7" refX="9" refY="3.5" orient="auto"><polygon points="0 0, 10 3.5, 0 7" fill="#1d4ed8"/></marker></defs>
        <rect width="${k.width}" height="${k.height}" fill="#f8fafc" />`;

      dcState.links.forEach((lnk, idx) => {
        const p1 = dcState.placed_nodes[lnk.from_id];
        const p2 = dcState.placed_nodes[lnk.to_id];
        if (!p1 || !p2) return;
        const ct = k.connector_types.find((c) => c.id === lnk.connector_id);
        const mx = (p1.x + p2.x) / 2;
        const my = (p1.y + p2.y) / 2 - 8;
        const g = document.createElementNS("http://www.w3.org/2000/svg", "g");
        g.innerHTML = `
          <line x1="${p1.x}" y1="${p1.y}" x2="${p2.x}" y2="${p2.y}" stroke="#1d4ed8" stroke-width="2.5" ${ct?.directed ? 'marker-end="url(#arrow)"' : ""} />
          <rect x="${mx - 42}" y="${my - 12}" width="84" height="20" rx="4" fill="#fff" stroke="#93c5fd" />
          <text x="${mx}" y="${my + 2}" text-anchor="middle" font-size="11" fill="#1e3a8a">${esc(ct?.label || lnk.connector_id)}</text>`;
        g.style.cursor = "pointer";
        g.addEventListener("contextmenu", (e) => {
          e.preventDefault();
          [lnk.from_id, lnk.to_id] = [lnk.to_id, lnk.from_id];
          commit();
        });
        g.addEventListener("click", () => {
          if (confirm("Remove this connector? (Tip: Right-click connector to reverse direction)")) {
            dcState.links.splice(idx, 1);
            commit();
          }
        });
        svg.appendChild(g);
      });

      for (const [nid, pos] of Object.entries(dcState.placed_nodes)) {
        const spec = k.nodes.find((n) => n.id === nid);
        const isSel = nid === firstNode || nid === secondNode;
        const g = document.createElementNS("http://www.w3.org/2000/svg", "g");
        g.style.cursor = "pointer";
        g.innerHTML = `
          <rect x="${pos.x - 55}" y="${pos.y - 22}" width="110" height="44" rx="8"
            fill="${isSel ? "#fef3c7" : "#dbeafe"}" stroke="${isSel ? "#d97706" : "#2563eb"}" stroke-width="2" />
          <text x="${pos.x}" y="${pos.y + 4}" text-anchor="middle" font-size="12" font-weight="700" fill="#0f172a">${esc(spec?.label || nid)}</text>`;
        g.addEventListener("click", (e) => {
          if (e.shiftKey && firstNode && firstNode !== nid) {
            secondNode = nid;
          } else {
            firstNode = nid;
            secondNode = null;
          }
          draw();
        });
        svg.appendChild(g);
      }

      palette.innerHTML = "<small class='muted'>1. Add nodes to canvas<br/>2. Click node 1, Shift+Click node 2<br/>3. Pick connector (Right-click line to reverse)</small>";
      k.nodes.forEach((n, idx) => {
        if (dcState.placed_nodes[n.id]) return;
        const b = document.createElement("button");
        b.className = "list-item-btn";
        b.textContent = `+ Place ${n.label}`;
        b.addEventListener("click", () => {
          dcState.placed_nodes[n.id] = { x: 100 + idx * 180, y: 125 };
          commit();
        });
        palette.appendChild(b);
      });
      if (firstNode && secondNode) {
        const lbl = document.createElement("strong");
        lbl.textContent = "Connect selected pair:";
        palette.appendChild(lbl);
        for (const ct of k.connector_types) {
          const b = document.createElement("button");
          b.className = "btn btn-primary btn-sm";
          b.textContent = ct.label;
          b.addEventListener("click", () => {
            dcState.links.push({ from_id: firstNode, to_id: secondNode, connector_id: ct.id });
            firstNode = null;
            secondNode = null;
            commit();
          });
          palette.appendChild(b);
        }
      }
    };
    draw();
    stage.appendChild(svg);
    wrap.append(stage, palette);
    container.appendChild(wrap);
  }
}

async function showAnswerNow() {
  const ex = state.exam;
  const q = currentQuestion();
  try {
    const res = await api("/api/sessions/check-answer", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ exam_id: ex.exam_id, question_id: q.id, answer: ex.answers[q.id] || null }),
    });
    const box = $("feedback-box");
    box.className = `feedback-box ${res.is_correct ? "ok" : "bad"}`;
    box.innerHTML = `<strong>${res.is_correct ? "✓ Correct!" : "✗ Incorrect"}</strong><div>${res.explanation_html || ""}</div>`;
    box.classList.remove("hidden");
    return res.is_correct;
  } catch (e) {
    toast(e.message);
    return false;
  }
}

async function handleNext() {
  const ex = state.exam;
  if (ex.training_mode) {
    const ok = await showAnswerNow();
    if (!ok) return;
  }
  if (ex.currentIndex < ex.questions.length - 1) {
    ex.currentIndex += 1;
    renderCurrentQuestion();
  } else {
    finishExam();
  }
}

async function saveSessionNow() {
  const ex = state.exam;
  try {
    const row = await api("/api/sessions/save", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        session_id: ex.savedSessionId,
        state: {
          exam_id: ex.exam_id,
          exam_hash: ex.exam_hash,
          candidate_name: ex.candidate_name,
          training_mode: ex.training_mode,
          timer_on: ex.timer_on,
          time_limit_sec: ex.time_limit_sec,
          elapsed_sec: ex.elapsedSec,
          current_index: ex.currentIndex,
          questions: ex.questions,
          answers: ex.answers,
          marked_ids: [...ex.markedIds],
        },
      }),
    });
    ex.savedSessionId = row.id;
    toast("Session saved! Returning to Exam Manager.");
    clearInterval(state.timerHandle);
    state.exam = null;
    showView("view-manager");
    await checkSavedBanner();
  } catch (e) {
    toast(e.message);
  }
}

async function finishExam() {
  const ex = state.exam;
  clearInterval(state.timerHandle);
  try {
    const res = await api("/api/sessions/finish", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        exam_id: ex.exam_id,
        saved_session_id: ex.savedSessionId,
        candidate_name: ex.candidate_name,
        elapsed_sec: ex.elapsedSec,
        question_ids: ex.questions.map((q) => q.id),
        answers: ex.answers,
        marked_ids: [...ex.markedIds],
      }),
    });
    state.exam = null;
    renderScoreReport(res.history_id, res.snapshot);
    await checkSavedBanner();
  } catch (e) {
    toast(e.message);
  }
}

function renderScoreReport(historyId, snapshot) {
  state.lastReport = { historyId, snapshot };
  const r = snapshot.report;
  showView("view-report");
  $("report-title").textContent = `Score Report — ${r.exam_title}`;
  $("report-meta").textContent = `Candidate: ${r.candidate_name} | Exam #: ${r.exam_number} | Time: ${r.elapsed_sec}s`;

  const disableViewAns = !state.options.enable_view_answers && !state.adminAuthorized;
  $("btn-report-review").classList.toggle("hidden", disableViewAns);
  const disablePrint = state.options.disable_print_report && !state.adminAuthorized;
  $("btn-report-print").classList.toggle("hidden", disablePrint);

  $("report-summary").innerHTML = `
    <div class="stat-card"><small>Result</small><strong class="${r.passed ? "badge-pass" : "badge-fail"}">${r.passed ? "PASS" : "FAIL"}</strong></div>
    <div class="stat-card"><small>Candidate Score</small><strong>${r.candidate_score}</strong></div>
    <div class="stat-card"><small>Passing Score</small><strong>${r.passing_score}</strong></div>
    <div class="stat-card"><small>Correct / Total</small><strong>${r.correct_count} / ${r.total_questions}</strong></div>
    <div class="stat-card"><small>Incorrect / Incomplete</small><strong>${r.incorrect_count} / ${r.incomplete_count}</strong></div>`;

  // SVG Section Performance Bar Chart
  const barH = 34;
  const svgH = Math.max(60, r.sections.length * barH + 20);
  const bars = r.sections.map((s, i) => {
    const y = 10 + i * barH;
    const w = Math.round((s.score_percent / 100) * 300);
    return `
      <text x="10" y="${y + 18}" font-size="12" fill="currentColor">${esc(s.section_title)}</text>
      <rect x="260" y="${y + 4}" width="300" height="18" rx="4" fill="#e2e8f0" />
      <rect x="260" y="${y + 4}" width="${w}" height="18" rx="4" fill="${s.score_percent >= 70 ? "#16a34a" : "#dc2626"}" />
      <text x="570" y="${y + 18}" font-size="12" font-weight="700" fill="currentColor">${s.score_percent}% (${s.correct_count}/${s.total_questions})</text>`;
  }).join("");
  $("report-chart").innerHTML = `<svg viewBox="0 0 680 ${svgH}" width="100%" style="max-width:680px">${bars}</svg>`;
  $("report-review-list").classList.add("hidden");
}

async function retakeSubset(mode) {
  const snap = state.lastReport?.snapshot;
  if (!snap) return;
  let ids = [];
  if (mode === "incorrect") ids = snap.report.question_results.filter((x) => !x.is_correct).map((x) => x.question_id);
  if (mode === "incomplete") ids = snap.report.question_results.filter((x) => x.is_incomplete).map((x) => x.question_id);
  if (mode === "marked") ids = snap.report.question_results.filter((x) => x.is_marked).map((x) => x.question_id);
  if (ids.length === 0) return toast(`No ${mode} questions to retake.`);
  const matchingExam = state.exams.find((e) => e.exam_number === snap.report.exam_number) || state.exams[0];
  if (!matchingExam) return toast("Exam source not found in list.");
  const resp = await api("/api/sessions/start", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({
      exam_id: matchingExam.id,
      retake_question_ids: ids,
      options: {
        candidate_name: snap.report.candidate_name,
        mode: { mode: "all" },
        training_mode: false,
        randomize_questions: false,
        randomize_choices: false,
        timer_on: true,
        custom_time_limit_minutes: null,
      },
    }),
  });
  beginExamRunner({ ...resp, answers: {}, markedIds: new Set(), currentIndex: 0, elapsedSec: 0, savedSessionId: null, paused: false, activeCaseTab: "question" });
}

function openGenericModal(title, htmlOrEl) {
  $("modal-generic-title").textContent = title;
  const body = $("modal-generic-body");
  body.innerHTML = "";
  if (typeof htmlOrEl === "string") body.innerHTML = htmlOrEl;
  else body.appendChild(htmlOrEl);
  $("modal-generic").classList.remove("hidden");
}

function openCalculator() {
  const wrap = document.createElement("div");
  wrap.innerHTML = `<input class="calc-display" id="calc-disp" value="0" readonly />
    <div class="calc-grid">
      ${["7","8","9","/","4","5","6","*","1","2","3","-","0",".","=","+","C","⌫","(",")"].map((k) => `<button class="btn">${k}</button>`).join("")}
    </div>`;
  let expr = "";
  const disp = wrap.querySelector("#calc-disp");
  wrap.querySelectorAll("button").forEach((b) => {
    b.addEventListener("click", () => {
      const v = b.textContent;
      if (v === "C") expr = "";
      else if (v === "⌫") expr = expr.slice(0, -1);
      else if (v === "=") {
        try {
          if (!/^[0-9+\-*/().\s]+$/.test(expr)) throw new Error("Invalid");
          expr = String(Function(`"use strict"; return (${expr || 0})`)());
        } catch { expr = "Error"; }
      } else {
        if (expr === "Error") expr = "";
        expr += v;
      }
      disp.value = expr || "0";
    });
  });
  openGenericModal("Calculator", wrap);
}

async function loadHistoryView(tab = "history") {
  try {
    showView("view-history");
    $("htab-history").classList.toggle("active", tab === "history");
    $("htab-sessions").classList.toggle("active", tab === "sessions");
    $("panel-history").classList.toggle("hidden", tab !== "history");
    $("panel-sessions").classList.toggle("hidden", tab !== "sessions");
    $("history-actions").classList.toggle("hidden", tab !== "history");

    const history = await api("/api/history");
    $("history-tbody").innerHTML = history.map((h) => `
      <tr>
        <td>${esc(h.exam_datetime.slice(0, 19).replace("T", " "))}</td>
        <td>${esc(h.candidate_name)}</td>
        <td>${esc(h.exam_name)}</td>
        <td><strong>${h.candidate_score}</strong></td>
        <td>${h.passing_score}</td>
        <td><strong class="${h.grade_passed ? "badge-pass" : "badge-fail"}">${h.grade_passed ? "PASS" : "FAIL"}</strong></td>
        <td class="toolbar">
          <button class="btn btn-primary btn-sm" data-hview="${h.id}">Report</button>
          <a class="btn btn-secondary btn-sm" href="/api/history/${h.id}/rtf">RTF</a>
        </td>
      </tr>`).join("");

    const sessions = await api("/api/sessions");
    $("sessions-tbody").innerHTML = sessions.map((s) => `
      <tr>
        <td>${esc(s.updated_at.slice(0, 19).replace("T", " "))}</td>
        <td>${esc(s.candidate_name)}</td>
        <td>${esc(s.exam_title)}</td>
        <td>${s.percent_complete}%</td>
        <td>${s.elapsed_sec}s</td>
        <td class="toolbar">
          <button class="btn btn-primary btn-sm" data-sresume="${s.id}">Resume</button>
          <button class="btn btn-danger btn-sm" data-sdel="${s.id}">Delete</button>
        </td>
      </tr>`).join("");
  } catch (e) {
    toast(e.message);
    showView("view-manager");
  }
}

function populateOptionsForm() {
  const o = state.options;
  $("opt-rand-q").checked = o.randomize_questions;
  $("opt-rand-c").checked = o.randomize_choices;
  $("opt-prev-rev").checked = o.enable_previous_and_review;
  $("opt-show-ans").checked = o.enable_show_answer;
  $("opt-pause").checked = o.enable_pause;
  $("opt-view-ans").checked = o.enable_view_answers;
  $("opt-calc").checked = o.enable_calculator;
  $("opt-scheme").value = o.color_scheme;
  $("opt-font").value = o.font_size_px;
  $("opt-hide-file").checked = o.hide_filename_column;
  $("opt-hide-num").checked = o.hide_real_exam_and_question_number;
  $("opt-dis-del-hist").checked = o.disable_delete_history;
  $("opt-dis-edit-list").checked = o.disable_edit_exam_list;
  $("opt-dis-mode").checked = o.disable_select_exam_mode;
  $("opt-dis-timer").checked = o.disable_timer_override;
  $("opt-dis-props").checked = o.disable_view_properties;
  $("opt-dis-print").checked = o.disable_print_report;
  $("opt-scan-startup").checked = o.scan_folder_on_startup;
  $("opt-reset-cand").checked = o.reset_candidate_name_each_exam;
  $("opt-def-cand").value = o.default_candidate_name;
  $("opt-use-pw").checked = o.use_admin_password;
  $("opt-pw-start").checked = o.require_password_start_exam;
  $("opt-pw-hist").checked = o.require_password_view_history;
}

// Event Wiring
$("btn-nav-manager").addEventListener("click", () => { showView("view-manager"); loadExams(); });
$("btn-nav-history").addEventListener("click", () => loadHistoryView("history"));
$("btn-open-saved").addEventListener("click", () => loadHistoryView("sessions"));
$("btn-nav-options").addEventListener("click", () => { populateOptionsForm(); showView("view-options"); });
$("htab-history").addEventListener("click", () => loadHistoryView("history"));
$("htab-sessions").addEventListener("click", () => loadHistoryView("sessions"));

$("quick-lang").addEventListener("change", async (e) => {
  state.options.language = e.target.value;
  applyAppearance();
  try {
    await api("/api/settings", { method: "PUT", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ options: state.options, new_admin_password: null }) });
  } catch {}
});

$("file-upload").addEventListener("change", async (e) => {
  const file = e.target.files[0];
  if (!file) return;
  const fd = new FormData();
  fd.append("file", file);
  try {
    await api("/api/exams/upload", { method: "POST", body: fd });
    toast("Exam package uploaded!");
    await loadExams();
  } catch (err) { toast(err.message); }
  e.target.value = "";
});

$("btn-rescan").addEventListener("click", async () => {
  const res = await api("/api/exams/scan", { method: "POST" });
  toast(`Scanned ${res.scanned} exam(s).`);
  await loadExams();
});

$("exam-tbody").addEventListener("click", async (e) => {
  const btn = e.target.closest("button");
  if (!btn) return;
  const id = Number(btn.dataset.id);
  const act = btn.dataset.act;
  if (act === "start") openStartModal(id);
  if (act === "props") {
    if (state.options.disable_view_properties && !state.adminAuthorized) return toast("Restricted by administrator");
    const d = await api(`/api/exams/${id}/details`);
    openGenericModal("Exam Properties", `
      <p><strong>Title:</strong> ${esc(d.record.title)}</p>
      <p><strong>Exam #:</strong> ${esc(d.record.exam_number)} | <strong>Type:</strong> ${esc(d.record.exam_type)}</p>
      <p><strong>Questions:</strong> ${d.record.questions_count} | <strong>Sections:</strong> ${d.record.sections_count} | <strong>Case Studies:</strong> ${d.case_studies_count}</p>
      <p><strong>Passing Score:</strong> ${d.record.passing_score} | <strong>Time Limit:</strong> ${d.record.time_limit_minutes} min</p>
      <p><strong>File:</strong> <code>${esc(d.record.file_path)}</code></p>
      <p class="muted">${esc(d.description)}</p>`);
  }
  if (act === "rename") {
    const cur = state.exams.find((x) => x.id === id)?.title || "";
    const title = prompt("New exam title:", cur);
    if (title && title.trim()) {
      try { await api(`/api/exams/${id}`, { method: "PATCH", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ title }) }); await loadExams(); }
      catch (err) { toast(err.message); }
    }
  }
  if (act === "del") {
    if (!confirm("Remove this exam from list?")) return;
    try { await api(`/api/exams/${id}`, { method: "DELETE" }); await loadExams(); }
    catch (err) { toast(err.message); }
  }
});

document.querySelectorAll('input[name="exam-mode"]').forEach((r) => {
  r.addEventListener("change", () => $("start-sections-box").classList.toggle("hidden", r.value !== "sections" || !r.checked));
});
$("btn-cancel-start").addEventListener("click", () => $("modal-start").classList.add("hidden"));
$("btn-confirm-start").addEventListener("click", confirmStartExam);

// Exam Runner Events
$("chk-mark").addEventListener("change", (e) => {
  const q = currentQuestion();
  if (e.target.checked) state.exam.markedIds.add(q.id);
  else state.exam.markedIds.delete(q.id);
});
$("font-slider").addEventListener("input", (e) => document.documentElement.style.setProperty("--q-font-size", `${e.target.value}px`));
$("btn-prev").addEventListener("click", () => { if (state.exam.currentIndex > 0) { state.exam.currentIndex -= 1; renderCurrentQuestion(); } });
$("btn-next").addEventListener("click", handleNext);
$("btn-show-answer").addEventListener("click", showAnswerNow);
$("btn-reset-q").addEventListener("click", () => { delete state.exam.answers[currentQuestion().id]; renderCurrentQuestion(); });
$("btn-pause").addEventListener("click", () => { state.exam.paused = true; $("paused-overlay").classList.remove("hidden"); $("exam-body").classList.add("hidden"); });
$("btn-resume-pause").addEventListener("click", () => { state.exam.paused = false; $("paused-overlay").classList.add("hidden"); $("exam-body").classList.remove("hidden"); });
$("btn-save-session").addEventListener("click", saveSessionNow);
$("btn-end-exam").addEventListener("click", () => { if (confirm("Finish exam and view score report?")) finishExam(); });
$("btn-calc").addEventListener("click", openCalculator);
$("btn-print-item").addEventListener("click", () => window.print());
$("btn-exhibit").addEventListener("click", () => {
  const q = currentQuestion();
  openGenericModal("Question Exhibits", q.exhibits.map((x) => renderExhibitHtml(x, state.exam.exam_id)).join(""));
});
$("btn-review").addEventListener("click", () => {
  const ex = state.exam;
  const grid = document.createElement("div");
  grid.className = "review-grid";
  ex.questions.forEach((q, idx) => {
    const ans = ex.answers[q.id];
    const empty = !ans || (ans.selected_ids?.length === 0) || (ans.text === "") || (ans.selected_region_ids?.length === 0) || (ans.ordered_ids?.length === 0);
    const cell = document.createElement("div");
    cell.className = `review-cell ${ex.markedIds.has(q.id) ? "marked" : ""} ${empty ? "incomplete" : ""}`;
    cell.innerHTML = `<strong>Q${idx + 1}</strong><br/><small>${ex.markedIds.has(q.id) ? "★ Marked" : empty ? "Unanswered" : "Answered"}</small>`;
    cell.addEventListener("click", () => {
      ex.currentIndex = idx;
      $("modal-generic").classList.add("hidden");
      renderCurrentQuestion();
    });
    grid.appendChild(cell);
  });
  openGenericModal("Review Items", grid);
});

$("tab-cs-question").addEventListener("click", () => setCaseTab("question", state.exam.case_studies.find((c) => c.id === currentQuestion().case_study_id)));
$("tab-cs-scenario").addEventListener("click", () => setCaseTab("scenario", state.exam.case_studies.find((c) => c.id === currentQuestion().case_study_id)));
$("tab-cs-exhibits").addEventListener("click", () => setCaseTab("exhibits", state.exam.case_studies.find((c) => c.id === currentQuestion().case_study_id)));

// Report Events
$("btn-report-exit").addEventListener("click", () => { showView("view-manager"); loadExams(); });
$("btn-report-print").addEventListener("click", () => window.print());
$("btn-report-rtf").addEventListener("click", () => { if (state.lastReport) window.location.href = `/api/history/${state.lastReport.historyId}/rtf`; });
$("btn-retake-incorrect").addEventListener("click", () => retakeSubset("incorrect"));
$("btn-retake-incomplete").addEventListener("click", () => retakeSubset("incomplete"));
$("btn-retake-marked").addEventListener("click", () => retakeSubset("marked"));
$("btn-report-review").addEventListener("click", () => {
  const list = $("report-review-list");
  list.classList.toggle("hidden");
  if (!list.classList.contains("hidden") && state.lastReport) {
    const snap = state.lastReport.snapshot;
    list.innerHTML = snap.questions.map((q, i) => {
      const res = snap.report.question_results[i];
      return `<div class="pane-box" style="margin-top:12px">
        <div class="section-header" style="margin-bottom:6px">
          <strong>Question ${i + 1}</strong>
          <span class="${res.is_correct ? "badge-pass" : "badge-fail"}">${res.is_correct ? "✓ Correct" : "✗ Incorrect"}</span>
        </div>
        ${q.prompt_html}
        <div class="muted" style="margin-top:6px"><strong>Explanation:</strong> ${q.explanation_html || "N/A"}</div>
      </div>`;
    }).join("");
  }
});

// History & Sessions Events
$("btn-exp-csv").addEventListener("click", () => (window.location.href = "/api/history/export?format=csv"));
$("btn-exp-xml").addEventListener("click", () => (window.location.href = "/api/history/export?format=xml"));
$("btn-exp-json").addEventListener("click", () => (window.location.href = "/api/history/export?format=json"));
$("btn-clear-history").addEventListener("click", async () => {
  if (!confirm("Delete all score history?")) return;
  try { await api("/api/history", { method: "DELETE" }); loadHistoryView("history"); } catch (e) { toast(e.message); }
});
$("btn-clear-sessions").addEventListener("click", async () => {
  if (!confirm("Delete all saved sessions?")) return;
  await api("/api/sessions", { method: "DELETE" });
  loadHistoryView("sessions");
  checkSavedBanner();
});
$("history-tbody").addEventListener("click", async (e) => {
  const btn = e.target.closest("[data-hview]");
  if (!btn) return;
  const row = await api(`/api/history/${btn.dataset.hview}`);
  if (row.full_snapshot_json) renderScoreReport(row.id, JSON.parse(row.full_snapshot_json));
});
$("sessions-tbody").addEventListener("click", async (e) => {
  const resBtn = e.target.closest("[data-sresume]");
  if (resBtn) {
    const data = await api(`/api/sessions/${resBtn.dataset.sresume}`);
    beginExamRunner({
      exam_id: data.state.exam_id,
      exam_title: data.exam_title,
      exam_number: data.exam_number,
      exam_hash: data.state.exam_hash,
      passing_score: data.passing_score,
      time_limit_sec: data.state.time_limit_sec,
      timer_on: data.state.timer_on,
      training_mode: data.state.training_mode,
      candidate_name: data.state.candidate_name,
      sections: data.sections,
      case_studies: data.case_studies,
      questions: data.state.questions,
      answers: data.state.answers,
      markedIds: new Set(data.state.marked_ids),
      currentIndex: data.state.current_index,
      elapsedSec: data.state.elapsed_sec,
      savedSessionId: data.session.id,
      paused: false,
      activeCaseTab: "question",
    });
  }
  const delBtn = e.target.closest("[data-sdel]");
  if (delBtn) {
    await api(`/api/sessions/${delBtn.dataset.sdel}`, { method: "DELETE" });
    loadHistoryView("sessions");
    checkSavedBanner();
  }
});

// Options & Admin
$("btn-save-options").addEventListener("click", async () => {
  const updated = {
    ...state.options,
    randomize_questions: $("opt-rand-q").checked,
    randomize_choices: $("opt-rand-c").checked,
    enable_previous_and_review: $("opt-prev-rev").checked,
    enable_show_answer: $("opt-show-ans").checked,
    enable_pause: $("opt-pause").checked,
    enable_view_answers: $("opt-view-ans").checked,
    enable_calculator: $("opt-calc").checked,
    color_scheme: $("opt-scheme").value,
    font_size_px: Number($("opt-font").value) || 16,
    hide_filename_column: $("opt-hide-file").checked,
    hide_real_exam_and_question_number: $("opt-hide-num").checked,
    disable_delete_history: $("opt-dis-del-hist").checked,
    disable_edit_exam_list: $("opt-dis-edit-list").checked,
    disable_select_exam_mode: $("opt-dis-mode").checked,
    disable_timer_override: $("opt-dis-timer").checked,
    disable_view_properties: $("opt-dis-props").checked,
    disable_print_report: $("opt-dis-print").checked,
    scan_folder_on_startup: $("opt-scan-startup").checked,
    reset_candidate_name_each_exam: $("opt-reset-cand").checked,
    default_candidate_name: $("opt-def-cand").value.trim() || "Candidate",
    use_admin_password: $("opt-use-pw").checked,
    require_password_start_exam: $("opt-pw-start").checked,
    require_password_view_history: $("opt-pw-hist").checked,
  };
  try {
    state.options = await api("/api/settings", {
      method: "PUT",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ options: updated, new_admin_password: $("opt-new-pw").value || null }),
    });
    $("opt-new-pw").value = "";
    applyAppearance();
    await refreshAdminStatus();
    toast("Settings saved!");
  } catch (e) { toast(e.message); }
});

$("btn-export-lang").addEventListener("click", () => {
  const blob = new Blob([JSON.stringify(I18N.en, null, 2)], { type: "application/json" });
  const a = document.createElement("a");
  a.href = URL.createObjectURL(blob);
  a.download = "custom_language.json";
  a.click();
});
$("import-lang-file").addEventListener("change", async (e) => {
  const file = e.target.files[0];
  if (!file) return;
  try {
    const pack = JSON.parse(await file.text());
    state.options.custom_translations = { ...(state.options.custom_translations || {}), [state.options.language]: pack };
    applyAppearance();
    toast("Custom language imported! Click Save Settings to persist.");
  } catch { toast("Invalid language JSON"); }
});

$("btn-admin-lock").addEventListener("click", async () => {
  const pw = prompt("Enter Administrator Password:");
  if (pw === null) return;
  try {
    const res = await api("/api/admin/unlock", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ password: pw }) });
    state.adminToken = res.token;
    sessionStorage.setItem("vce_admin_token", res.token);
    await refreshAdminStatus();
    await loadExams();
    toast("Admin unlocked!");
  } catch (e) { toast(e.message); }
});

$("btn-close-generic").addEventListener("click", () => $("modal-generic").classList.add("hidden"));

// Keyboard Shortcuts matching VCEPlayer
document.addEventListener("keydown", (e) => {
  if (!state.exam || state.exam.paused) return;
  if (e.target.tagName === "INPUT" || e.target.tagName === "TEXTAREA") return;
  if (e.altKey && e.key.toLowerCase() === "m") { e.preventDefault(); $("chk-mark").click(); }
  if (e.altKey && e.key.toLowerCase() === "p") { e.preventDefault(); $("btn-prev").click(); }
  if (e.altKey && e.key.toLowerCase() === "n") { e.preventDefault(); $("btn-next").click(); }
  if (e.altKey && e.key.toLowerCase() === "s") { e.preventDefault(); $("btn-pause").click(); }
  if (e.altKey && e.key.toLowerCase() === "v") { e.preventDefault(); $("btn-save-session").click(); }
  if (e.altKey && e.key.toLowerCase() === "e") { e.preventDefault(); $("btn-end-exam").click(); }
  if (e.altKey && e.key.toLowerCase() === "r") { e.preventDefault(); $("btn-reset-q").click(); }
  if (e.ctrlKey && e.key.toLowerCase() === "s") { e.preventDefault(); $("btn-show-answer").click(); }
});

loadInitial();
