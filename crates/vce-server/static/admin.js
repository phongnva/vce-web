const $ = (id) => document.getElementById(id);

const state = {
  token: sessionStorage.getItem("vce_admin_token") || "",
  options: null,
  exams: [],
};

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
  el._t = setTimeout(() => el.classList.add("hidden"), 3000);
}

async function api(path, opts = {}) {
  const headers = new Headers(opts.headers || {});
  if (state.token) headers.set("X-Admin-Token", state.token);
  const res = await fetch(path, { ...opts, headers });
  if (!res.ok) {
    let msg = `HTTP ${res.status}`;
    try {
      const data = await res.json();
      if (data.error) msg = data.error;
    } catch {}
    throw new Error(msg);
  }
  if (res.status === 204) return null;
  const ct = res.headers.get("content-type") || "";
  return ct.includes("application/json") ? res.json() : res.text();
}

function setAdminTab(tab) {
  for (const t of ["exams", "users", "options", "history"]) {
    $(`atab-${t}`).classList.toggle("active", t === tab);
    $(`apanel-${t}`).classList.toggle("hidden", t !== tab);
  }
  if (tab === "exams") loadExams();
  if (tab === "users") loadUsers();
  if (tab === "options") loadOptions();
  if (tab === "history") loadHistoryAndSessions();
}

const AUTH_ERR_MSGS = {
  google_not_configured: "Google OAuth chưa được cấu hình trên server.",
  invalid_state: "Phiên đăng nhập Google đã hết hạn hoặc không hợp lệ. Vui lòng thử lại.",
  oauth_denied: "Đăng nhập Google đã bị hủy.",
  oauth_exchange_failed: "Không thể kết nối Google lúc này. Bạn vẫn có thể dùng Mật khẩu Admin Local bên dưới.",
  oauth_userinfo_failed: "Không lấy được thông tin tài khoản Google. Bạn vẫn có thể dùng Mật khẩu Admin Local bên dưới.",
  account_disabled: "Tài khoản này đang bị khóa bởi quản trị viên.",
};

async function checkAuthAndInit() {
  try {
    const params = new URLSearchParams(window.location.search);
    const urlAuthErr = params.get("auth_error");
    if (urlAuthErr) {
      params.delete("auth_error");
      const clean = params.toString();
      history.replaceState({}, "", window.location.pathname + (clean ? `?${clean}` : ""));
    }

    const st = await api("/api/admin/status");
    const ok = Boolean(st.authorized);
    $("admin-login-card").classList.toggle("hidden", ok);
    $("admin-console").classList.toggle("hidden", !ok);
    $("btn-admin-logout").classList.toggle("hidden", !ok);
    $("admin-google-wrap")?.classList.toggle("hidden", !st.google_enabled);

    const pill = $("admin-user-pill");
    if (pill) {
      if (ok && st.user) {
        pill.textContent = `👤 ${st.user.display_name || st.user.email} (admin)`;
        pill.classList.remove("hidden");
      } else {
        pill.classList.add("hidden");
      }
    }

    const errBox = $("admin-auth-error");
    const switchBtn = $("btn-admin-switch-user");
    let errText = urlAuthErr ? (AUTH_ERR_MSGS[urlAuthErr] || `Lỗi đăng nhập: ${urlAuthErr}`) : "";
    if (!errText && st.oauth_denied && st.user) {
      errText = `Tài khoản Google ${st.user.email} chưa có quyền Admin (/admexam). Vui lòng đổi tài khoản Google Admin hoặc dùng mật khẩu Admin Local bên dưới.`;
    }
    if (errBox) {
      errBox.textContent = errText;
      errBox.classList.toggle("hidden", !errText);
    }
    if (switchBtn) {
      switchBtn.classList.toggle("hidden", !(st.oauth_denied && st.user));
    }

    if (ok) {
      await loadOptions();
      await loadExams();
    }
  } catch (e) {
    toast(e.message);
  }
}

function fileNameOnly(path) {
  const s = String(path ?? "");
  return s.split(/[\\/]/).pop() || s;
}

async function loadExams() {
  state.exams = await api("/api/exams");
  $("admin-exam-tbody").innerHTML = state.exams.map((ex) => `
    <tr>
      <td><strong>${esc(ex.title)}</strong></td>
      <td>${esc(ex.exam_number)}</td>
      <td>${esc(ex.exam_type)}</td>
      <td>${ex.questions_count}</td>
      <td>${ex.time_limit_minutes}m</td>
      <td>${ex.passing_score}</td>
      <td><code>${esc(fileNameOnly(ex.file_path))}</code></td>
      <td><strong class="${ex.enabled ? "badge-pass" : "badge-fail"}">${ex.enabled ? "● Đang bật" : "○ Đang tắt"}</strong>${ex.has_password ? ' <span class="pill" style="font-size:11px;margin-left:4px" title="Đề yêu cầu mật khẩu">🔒 MK</span>' : ""}</td>
      <td>
        <select class="select-compact" data-act="access" data-id="${ex.id}" style="padding:4px 6px;font-size:0.82rem">
          <option value="public" ${ex.access_mode === "public" ? "selected" : ""}>Public</option>
          <option value="login_required" ${!ex.access_mode || ex.access_mode === "login_required" ? "selected" : ""}>Cần Login</option>
          <option value="restricted" ${ex.access_mode === "restricted" ? "selected" : ""}>VIP / Giới hạn</option>
        </select>
      </td>
      <td class="toolbar">
        <button class="btn ${ex.enabled ? "btn-secondary" : "btn-primary"} btn-sm" data-act="toggle" data-enabled="${ex.enabled ? "1" : "0"}" data-id="${ex.id}">${ex.enabled ? "Tắt" : "Bật"}</button>
        <button class="btn btn-secondary btn-sm" data-act="password" data-has-pw="${ex.has_password ? "1" : "0"}" data-id="${ex.id}">Mật khẩu</button>
        <button class="btn btn-secondary btn-sm" data-act="props" data-id="${ex.id}">Props</button>
        <button class="btn btn-secondary btn-sm" data-act="rename" data-id="${ex.id}">Rename</button>
        <button class="btn btn-danger btn-sm" data-act="del" data-id="${ex.id}">Del</button>
      </td>
    </tr>`).join("");
}

async function loadOptions() {
  const o = await api("/api/settings");
  state.options = o;
  document.body.className = `theme-${o.color_scheme || "classic"}`;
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
  $("opt-req-user-login").checked = o.require_user_login !== false;
  $("opt-allow-local-user").checked = o.allow_local_user_login !== false;
}

async function loadUsers() {
  try {
    const users = await api("/api/admin/users");
    const tbody = $("admin-users-tbody");
    if (users.length === 0) {
      tbody.innerHTML = `<tr><td colspan="8" class="muted" style="text-align:center;padding:18px">Chưa có người dùng nào đăng nhập.</td></tr>`;
      return;
    }
    tbody.innerHTML = users.map((u) => `
      <tr>
        <td>${u.id}</td>
        <td>${esc(u.email)}</td>
        <td><strong>${esc(u.display_name)}</strong></td>
        <td><span class="pill">${esc(u.auth_provider)}</span></td>
        <td>
          <select class="select-compact" data-uact="role" data-uid="${u.id}" style="padding:4px 6px;font-size:0.82rem">
            <option value="user" ${u.role === "user" ? "selected" : ""}>user</option>
            <option value="vip" ${u.role === "vip" ? "selected" : ""}>vip</option>
            <option value="admin" ${u.role === "admin" ? "selected" : ""}>admin</option>
          </select>
        </td>
        <td><strong class="${u.is_active ? "badge-pass" : "badge-fail"}">${u.is_active ? "● Hoạt động" : "○ Đã khóa"}</strong></td>
        <td>${esc(formatDateTime(u.last_login_at))}</td>
        <td class="toolbar">
          <button class="btn ${u.is_active ? "btn-danger" : "btn-primary"} btn-sm" data-uact="toggle-active" data-active="${u.is_active ? "1" : "0"}" data-uid="${u.id}">${u.is_active ? "Khóa" : "Mở khóa"}</button>
        </td>
      </tr>`).join("");
  } catch (err) {
    toast(err.message);
  }
}

function formatDateTime(iso) {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return String(iso ?? "").slice(0, 19).replace("T", " ");
  return new Intl.DateTimeFormat("sv-SE", {
    timeZone: "Asia/Ho_Chi_Minh",
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
    hour12: false,
  }).format(d);
}

async function loadHistoryAndSessions() {
  const [history, sessions] = await Promise.all([api("/api/history"), api("/api/sessions")]);
  $("admin-history-tbody").innerHTML = history.map((h) => `
    <tr>
      <td>${esc(formatDateTime(h.exam_datetime))}</td>
      <td>${esc(h.candidate_name)}</td>
      <td>${esc(h.exam_name)}</td>
      <td><strong>${h.candidate_score}</strong></td>
      <td>${h.passing_score}</td>
      <td><strong class="${h.grade_passed ? "badge-pass" : "badge-fail"}">${h.grade_passed ? "PASS" : "FAIL"}</strong></td>
      <td><a class="btn btn-secondary btn-sm" href="/api/history/${h.id}/rtf">RTF</a></td>
    </tr>`).join("");

  $("admin-sessions-tbody").innerHTML = sessions.map((s) => `
    <tr>
      <td>${esc(formatDateTime(s.updated_at))}</td>
      <td>${esc(s.candidate_name)}</td>
      <td>${esc(s.exam_title)}</td>
      <td>${s.percent_complete}%</td>
      <td>${s.elapsed_sec}s</td>
      <td><button class="btn btn-danger btn-sm" data-sdel="${s.id}">Delete</button></td>
    </tr>`).join("");
}

// Event bindings
$("admin-login-form").addEventListener("submit", async (e) => {
  e.preventDefault();
  const pw = $("admin-pw-input").value;
  try {
    const res = await api("/api/admin/unlock", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ password: pw }),
    });
    state.token = res.token;
    sessionStorage.setItem("vce_admin_token", res.token);
    $("admin-pw-input").value = "";
    toast("Đăng nhập Admin thành công!");
    await checkAuthAndInit();
  } catch (err) {
    toast(err.message);
  }
});

$("btn-admin-google-login")?.addEventListener("click", () => {
  window.location.href = "/api/auth/google/login?next=/admexam";
});

$("btn-admin-switch-user")?.addEventListener("click", async () => {
  try { await api("/api/auth/logout", { method: "POST" }); } catch {}
  await checkAuthAndInit();
});

$("btn-admin-logout").addEventListener("click", async () => {
  if (state.token) {
    try { await api("/api/admin/lock", { method: "POST" }); } catch {}
  }
  try { await api("/api/auth/logout", { method: "POST" }); } catch {}
  state.token = "";
  sessionStorage.removeItem("vce_admin_token");
  toast("Đã đăng xuất Admin.");
  await checkAuthAndInit();
});

$("atab-exams").addEventListener("click", () => setAdminTab("exams"));
$("atab-users").addEventListener("click", () => setAdminTab("users"));
$("atab-options").addEventListener("click", () => setAdminTab("options"));
$("atab-history").addEventListener("click", () => setAdminTab("history"));

$("admin-file-upload").addEventListener("change", async (e) => {
  const file = e.target.files[0];
  if (!file) return;
  const fd = new FormData();
  fd.append("file", file);
  try {
    await api("/api/exams/upload", { method: "POST", body: fd });
    toast("Đã thêm đề thi thành công!");
    await loadExams();
  } catch (err) {
    toast(err.message);
  }
  e.target.value = "";
});

$("admin-btn-rescan").addEventListener("click", async () => {
  try {
    const res = await api("/api/exams/scan", { method: "POST" });
    toast(`Đã quét ${res.scanned} đề thi.`);
    await loadExams();
  } catch (err) {
    toast(err.message);
  }
});

$("admin-btn-refresh").addEventListener("click", async () => {
  await loadExams();
  toast("Đã làm mới danh sách đề.");
});

$("admin-exam-tbody").addEventListener("click", async (e) => {
  const btn = e.target.closest("button");
  if (!btn) return;
  const id = Number(btn.dataset.id);
  const act = btn.dataset.act;
  if (act === "toggle") {
    const nextEnabled = btn.dataset.enabled !== "1";
    try {
      await api(`/api/exams/${id}/enabled`, {
        method: "PATCH",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ enabled: nextEnabled }),
      });
      toast(nextEnabled ? "Đã bật đề thi cho người dùng!" : "Đã tắt đề thi khỏi trang chủ.");
      await loadExams();
    } catch (err) { toast(err.message); }
  } else if (act === "password") {
    const cur = state.exams.find((x) => x.id === id);
    const hasPw = Boolean(cur?.has_password);
    $("modal-generic-title").textContent = `Mật khẩu đề: ${cur?.title || ""}`;
    $("modal-generic-body").innerHTML = `
      <p class="muted">Đặt mật khẩu riêng cho đề thi này. Nếu để trống (Null), thí sinh có thể vào thi ngay không cần mật khẩu.</p>
      <form id="exam-pw-form" class="field">
        <label class="field">Mật khẩu mới
          <input type="password" id="exam-pw-modal-input" class="fib-input" placeholder="Nhập mật khẩu (để trống = xóa mật khẩu)" autocomplete="new-password" />
        </label>
        <div class="modal-actions" style="margin-top:12px">
          ${hasPw ? '<button type="button" class="btn btn-secondary" id="btn-clear-exam-pw">Xóa mật khẩu (Null)</button>' : ""}
          <button type="submit" class="btn btn-primary">Lưu mật khẩu</button>
        </div>
      </form>`;
    $("modal-generic").classList.remove("hidden");
    $("exam-pw-modal-input").focus();
    const submitExamPw = async (pwVal) => {
      try {
        await api(`/api/exams/${id}/password`, {
          method: "PATCH",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ password: pwVal && pwVal.trim() ? pwVal.trim() : null }),
        });
        toast(pwVal && pwVal.trim() ? "Đã đặt mật khẩu cho đề thi!" : "Đã xóa mật khẩu đề thi (Null)!");
        $("modal-generic").classList.add("hidden");
        await loadExams();
      } catch (err) {
        toast(err.message);
      }
    };
    $("exam-pw-form").addEventListener("submit", async (ev) => {
      ev.preventDefault();
      await submitExamPw($("exam-pw-modal-input").value);
    });
    const clrBtn = $("btn-clear-exam-pw");
    if (clrBtn) clrBtn.addEventListener("click", () => submitExamPw(null));
  } else if (act === "props") {
    const d = await api(`/api/exams/${id}/details`);
    $("modal-generic-title").textContent = "Exam Properties";
    $("modal-generic-body").innerHTML = `
      <p><strong>Title:</strong> ${esc(d.record.title)}</p>
      <p><strong>Exam #:</strong> ${esc(d.record.exam_number)} | <strong>Type:</strong> ${esc(d.record.exam_type)}</p>
      <p><strong>Questions:</strong> ${d.record.questions_count} | <strong>Sections:</strong> ${d.record.sections_count} | <strong>Case Studies:</strong> ${d.case_studies_count}</p>
      <p><strong>Passing Score:</strong> ${d.record.passing_score} | <strong>Time Limit:</strong> ${d.record.time_limit_minutes} min</p>
      <p><strong>File:</strong> <code>${esc(d.record.file_path)}</code></p>`;
    $("modal-generic").classList.remove("hidden");
  } else if (act === "rename") {
    const cur = state.exams.find((x) => x.id === id)?.title || "";
    const title = prompt("Tiêu đề mới:", cur);
    if (title && title.trim()) {
      try {
        await api(`/api/exams/${id}`, { method: "PATCH", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ title }) });
        await loadExams();
      } catch (err) { toast(err.message); }
    }
  } else if (act === "del") {
    if (!confirm("Xóa đề thi này khỏi danh sách?")) return;
    try {
      await api(`/api/exams/${id}`, { method: "DELETE" });
      await loadExams();
    } catch (err) { toast(err.message); }
  }
});

$("admin-exam-tbody").addEventListener("change", async (e) => {
  const sel = e.target.closest('select[data-act="access"]');
  if (!sel) return;
  const id = Number(sel.dataset.id);
  try {
    await api(`/api/exams/${id}/access`, {
      method: "PATCH",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ access_mode: sel.value }),
    });
    toast(`Đã cập nhật quyền truy cập: ${sel.value}`);
  } catch (err) {
    toast(err.message);
    await loadExams();
  }
});

$("admin-users-tbody").addEventListener("change", async (e) => {
  const sel = e.target.closest('select[data-uact="role"]');
  if (!sel) return;
  const uid = Number(sel.dataset.uid);
  try {
    await api(`/api/admin/users/${uid}`, {
      method: "PATCH",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ role: sel.value }),
    });
    toast(`Đã đổi role user #${uid} thành ${sel.value}`);
  } catch (err) {
    toast(err.message);
    await loadUsers();
  }
});

$("admin-users-tbody").addEventListener("click", async (e) => {
  const btn = e.target.closest('button[data-uact="toggle-active"]');
  if (!btn) return;
  const uid = Number(btn.dataset.uid);
  const nextActive = btn.dataset.active !== "1";
  try {
    await api(`/api/admin/users/${uid}`, {
      method: "PATCH",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ is_active: nextActive }),
    });
    toast(nextActive ? "Đã mở khóa tài khoản!" : "Đã khóa tài khoản!");
    await loadUsers();
  } catch (err) {
    toast(err.message);
  }
});

$("btn-admin-refresh-users").addEventListener("click", loadUsers);
$("btn-admin-create-user").addEventListener("click", () => {
  $("modal-generic-title").textContent = "Tạo tài khoản User Local (dự phòng)";
  $("modal-generic-body").innerHTML = `
    <form id="admin-create-user-form" class="field">
      <label class="field">Email <input type="email" id="cu-email" class="fib-input" required /></label>
      <label class="field">Tên hiển thị <input type="text" id="cu-name" class="fib-input" required /></label>
      <label class="field">Mật khẩu (tối thiểu 6 ký tự) <input type="password" id="cu-pw" class="fib-input" required minlength="6" /></label>
      <label class="field">Role
        <select id="cu-role" class="select-compact">
          <option value="user">user</option>
          <option value="vip">vip</option>
          <option value="admin">admin</option>
        </select>
      </label>
      <div class="modal-actions"><button type="submit" class="btn btn-primary">Tạo tài khoản</button></div>
    </form>`;
  $("modal-generic").classList.remove("hidden");
  $("admin-create-user-form").addEventListener("submit", async (ev) => {
    ev.preventDefault();
    try {
      await api("/api/admin/users", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          email: $("cu-email").value.trim(),
          display_name: $("cu-name").value.trim(),
          password: $("cu-pw").value,
          role: $("cu-role").value,
        }),
      });
      $("modal-generic").classList.add("hidden");
      toast("Đã tạo tài khoản User Local!");
      await loadUsers();
    } catch (err) {
      toast(err.message);
    }
  });
});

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
    require_user_login: $("opt-req-user-login").checked,
    allow_local_user_login: $("opt-allow-local-user").checked,
  };
  try {
    state.options = await api("/api/settings", {
      method: "PUT",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ options: updated, new_admin_password: $("opt-new-pw").value || null }),
    });
    $("opt-new-pw").value = "";
    document.body.className = `theme-${state.options.color_scheme || "classic"}`;
    toast("Đã lưu cài đặt!");
  } catch (err) { toast(err.message); }
});

$("btn-export-lang").addEventListener("click", async () => {
  const sample = {
    nav_exams: "Danh sách đề",
    nav_history: "Lịch sử & Phiên lưu",
    exam_list_title: "Danh sách đề thi",
    exam_list_desc: "Chọn một bộ đề bên dưới để bắt đầu luyện thi hoặc làm bài kiểm tra.",
  };
  const blob = new Blob([JSON.stringify(sample, null, 2)], { type: "application/json" });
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
    toast("Đã nạp gói ngôn ngữ! Nhấn Save Settings để lưu.");
  } catch { toast("Invalid language JSON"); }
});

$("admin-clear-history").addEventListener("click", async () => {
  if (!confirm("Xóa toàn bộ lịch sử điểm?")) return;
  try { await api("/api/history", { method: "DELETE" }); await loadHistoryAndSessions(); }
  catch (err) { toast(err.message); }
});

$("admin-clear-sessions").addEventListener("click", async () => {
  if (!confirm("Xóa toàn bộ phiên đang lưu?")) return;
  try { await api("/api/sessions", { method: "DELETE" }); await loadHistoryAndSessions(); }
  catch (err) { toast(err.message); }
});

$("admin-sessions-tbody").addEventListener("click", async (e) => {
  const btn = e.target.closest("[data-sdel]");
  if (!btn) return;
  await api(`/api/sessions/${btn.dataset.sdel}`, { method: "DELETE" });
  await loadHistoryAndSessions();
});

$("btn-close-generic").addEventListener("click", () => $("modal-generic").classList.add("hidden"));

checkAuthAndInit();
