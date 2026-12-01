# Hướng Dẫn Sử Dụng Certificate Practice (`vce-web`)

Tài liệu hướng dẫn sử dụng đầy đủ cho thí sinh, người tạo đề và quản trị viên vận hành ứng dụng **Certificate Practice** (viết bằng Rust + Axum + SQLite + Docker).

---

## 1. Truy Cập Ứng Dụng

- **Trang thi (Thí sinh):** `https://training.tpa-space.site/` (hoặc `http://192.168.1.5:8080/`)
- **Trang quản trị (Admin):** `https://training.tpa-space.site/admexam` (hoặc `http://192.168.1.5:8080/admexam`)
- **Health check API:** `GET /healthz` → trả về `{"status":"ok"}`
- Khi bấm vào logo **Certificate Practice** ở góc trên bên trái sẽ quay về trang chủ danh sách đề thi.

---

## 2. Giao Diện Trang Thi (`/`) & Đăng Nhập

Trên thanh điều hướng trên cùng gồm có:
- **Logo `CP Certificate Practice`**: Bấm vào để quay về màn hình danh sách đề.
- **Danh sách đề (`Exam List`)**: Hiển thị các bộ đề đang được Admin **bật** (`enabled`), kèm huy hiệu quyền truy cập (ví dụ đề `🔒` đặt mật khẩu riêng, hoặc đề giới hạn `vip`).
- **Lịch sử & Phiên lưu (`History & Sessions`)**: Xem kết quả các lần thi trước và khôi phục bài thi đang làm dở (dữ liệu tách riêng theo từng tài khoản; múi giờ `GMT+7`).
- **Chọn ngôn ngữ nhanh**: Chuyển đổi tức thì giữa `Tiếng Việt`, `English`, `Deutsch`, `Français`, `Русский`.
- **Đăng nhập / Tài khoản (`Đăng nhập`)**:
  - **Đăng nhập bằng Google**: Xác thực OAuth 2.0 + PKCE nhanh bằng tài khoản Gmail.
  - **Tài khoản Email Local** *(dự phòng)*: Đăng nhập hoặc đăng ký tài khoản email/mật khẩu cục bộ ngay trên modal.
  - **Tài khoản Admin Local** *(dự phòng khi OAuth gặp lỗi)*: Mục **"dự phòng OAuth lỗi"** ở cuối modal cho phép nhập mật khẩu Admin để vào làm bài ngay.

> Trang thi không hiển thị tên tệp nguồn, không hiển thị dòng `File` trong `Exam Properties`, và không chứa các nút chỉnh sửa của quản trị viên.

---

## 3. Bắt Đầu Làm Bài Thi (Start Examination)

Nhấn **`Start`** trên một đề thi để mở hộp thoại cấu hình:

1. **Candidate Name**: Nhập tên thí sinh (sẽ xuất hiện trên Score Report và History).
2. **Mật khẩu đề thi** *(chỉ hiển thị nếu Admin có đặt mật khẩu riêng cho đề đó)*: Nhập đúng mật khẩu để vào thi. Nếu Admin để trống (`Null`), ô này sẽ ẩn và thí sinh vào thi trực tiếp.
3. **Chọn 1 trong 5 chế độ lấy câu hỏi (Exam Mode)**:
   - **Take selected exam (all questions)**: Làm toàn bộ câu hỏi (bắt buộc đối với đề `case_study`).
   - **Take questions from selected sections**: Chỉ chọn các Section muốn ôn tập.
   - **Take N questions**: Lấy `N` câu hỏi.
   - **Take range from N to M**: Làm theo khoảng thứ tự câu từ `N` đến `M`.
   - **Answered incorrectly at least N time(s)**: Chỉ lọc những câu mà thí sinh này đã trả lời sai từ `N` lần trở lên trên bộ đề đó.
4. **Training Mode (instant feedback)**:
   - **Khi tắt Training Mode (Exam Mode)**: Hệ thống **tự động xáo trộn (random)** thứ tự câu hỏi và các đáp án hợp lệ.
   - **Khi bật Training Mode**: Mỗi lần nhấn **Next**, hệ thống kiểm tra đáp án ngay lập tức, hiển thị giải thích nếu sai (và giữ bạn ở lại câu đó) hoặc báo đúng và chuyển câu tiếp theo; thứ tự xáo trộn theo cấu hình trong Options.
5. **Timer On & Thời gian**: Bật/tắt đồng hồ đếm ngược và tùy chỉnh số phút làm bài.

Nhấn **`Begin Exam`** để vào phòng thi.

---

## 4. Hướng Dẫn Thao Tác Trong Phòng Thi & 9 Dạng Câu Hỏi

### 4.1. Bố cục giao diện, Thanh điều khiển & Phím tắt
Phòng thi chia làm 3 vùng rõ ràng:
- **Thanh HUD phía trên**: Tên đề, tiến độ (`Question X / Y`), chế độ (`Exam Mode` / `Training Mode`), nút đánh dấu (`Alt+M`), thanh cỡ chữ (`A — A`, `13px–24px`), đồng hồ đếm ngược, `Calc`, `Pause`, `Save Session`, `End Exam`.
- **Chân trang góc dưới bên trái**: `Review Items`, `Exhibits`, `Reset`, `Print Item`.
- **Chân trang góc dưới bên phải** *(cụm thao tác làm bài chính, thứ tự từ trái sang phải)*: **`Show Answer`**, **`← Previous`**, **`Next →`** (trên màn hình nhỏ cụm này tự động đưa lên trên để bấm nhanh).

| Nút chức năng | Phím tắt | Mô tả |
| :--- | :--- | :--- |
| **Mark** | `Alt + M` | Đánh dấu câu hỏi để kiểm tra lại sau. |
| **Show Answer** | `Ctrl + S` | Chấm thử câu hiện tại ngay lập tức: tô **xanh lá** đáp án đúng, tô **đỏ** đáp án sai đang chọn, và mở khung **Answer / Explanation** nền vàng chuẩn VCE Player. Khi bật **Training Mode**, hệ thống tự tô sáng các **từ khóa trọng tâm ngắn gọn** trong câu hỏi (vàng) và đáp án đúng (xanh lá) để học và ghi nhớ nhanh. |
| **Previous / Next** | `Alt + P` / `Alt + N` | Chuyển về câu trước hoặc sang câu kế tiếp (`Finish ✓` ở câu cuối). |
| **Pause** | `Alt + S` | Tạm dừng đồng hồ và che nội dung câu hỏi. |
| **Save Session** | `Alt + V` | Lưu toàn bộ tiến trình đang làm (đáp án, câu đánh dấu, thời gian) và quay về trang chính. |
| **End Exam** | `Alt + E` | Nộp bài thi và chuyển sang màn hình Score Report. |
| **Reset** | `Alt + R` | Xóa câu trả lời hiện tại của câu đang xem. |
| **Review Items** | — | Mở lưới tổng quan các câu đã trả lời, chưa trả lời (viền nét đứt) và đã đánh dấu (`★ Marked`); nhấp vào ô bất kỳ để nhảy tới câu đó. |
| **Exhibits** | — | Mở hình ảnh/tài liệu đính kèm riêng của câu hỏi (nếu có). |
| **Calc** | — | Mở máy tính bỏ túi tích hợp. |
| **Thanh trượt `A — A`** | — | Tăng/giảm cỡ chữ nội dung câu hỏi từ `13px` đến `24px`. |

### 4.2. Cách trả lời 9 dạng câu hỏi tương tác
1. **Multiple Choice** *(1 hoặc nhiều đáp án)*: Nhấp trực tiếp vào dòng lựa chọn hoặc ô radio/checkbox. Nếu có giới hạn số lựa chọn (`max_selections`), hệ thống sẽ thông báo khi chọn vượt mức.
2. **Fill in the Blank**: Nhập câu trả lời vào ô văn bản (hệ thống hỗ trợ nhiều đáp án đúng hợp lệ và tùy chọn phân biệt chữ hoa/thường theo cấu hình đề).
3. **Select and Place**: Kéo thả thẻ đáp án từ cột bên phải vào các ô đích trên sơ đồ; hoặc nhấp chọn thẻ rồi nhấp vào ô đích. Nhấp vào ô đã điền để xóa lựa chọn.
4. **Point and Shoot**: Nhấp trực tiếp lên vị trí mục tiêu trên hình ảnh sơ đồ để di chuyển hồng tâm màu đỏ.
5. **Hot Area**: Nhấp vào các vùng viền nét đứt trên sơ đồ để chọn/bỏ chọn (vùng được chọn sẽ chuyển sang nền xám đậm).
6. **Create a Tree**:
   - Biểu tượng `▲` (đỏ): Nút tiêu đề bị khóa, không thêm được item.
   - Biểu tượng `■` (xanh dương): Nút đích có thể nhận item — nhấp chọn nút này trước, sau đó nhấp vào lựa chọn bên phải để gắn vào cây.
   - Biểu tượng `●` (xanh lá): Item đã gắn vào cây (nhấn **Remove** để gỡ ra).
7. **Build List and Reorder**: Nhấp chọn item ở cột phải (**Available Choices**) để đưa sang cột trái (**Answer List**), dùng nút `↑`, `↓` để sắp xếp đúng thứ tự hoặc `✕` để bỏ ra.
8. **Drop and Connect**:
   - Nhấn **`+ Place ...`** ở cột phải để đưa từng node lên canvas.
   - Nhấp node nguồn, giữ **`Shift` + nhấp** node đích, sau đó chọn loại đường nối (Connector) bên cột phải.
   - **Chuột phải** lên đường nối để đảo chiều mũi tên; **nhấp chuột trái** lên đường nối để xóa.
9. **Case Study**: Thanh chuyển tab ở phía trên câu hỏi cho phép chuyển nhanh giữa **Question (`Alt+Q`)**, **Case Study (`Alt+C`)** (đọc ngữ cảnh nhiều trang) và **Case Exhibits (`Alt+X`)** (xem sơ đồ tình huống).

---

## 5. Báo Cáo Điểm, Lịch Sử & Phiên Đã Lưu

### 5.1. Màn hình Score Report (sau khi nộp bài)
- Hiển thị kết quả **PASS / FAIL**, điểm số thí sinh, điểm chuẩn (`Passing Score`), số câu đúng/sai/chưa làm, thời gian làm bài và **biểu đồ SVG tỷ lệ đúng theo từng Section**.
- **Review Answers**: Mở danh sách toàn bộ câu hỏi kèm trạng thái Đúng/Sai và phần giải thích chi tiết.
- **Thi lại nhanh (Retake)**:
  - `Retake Incorrect`: Thi lại riêng các câu làm sai.
  - `Retake Incomplete`: Thi lại các câu bỏ trống.
  - `Retake Marked`: Thi lại các câu đã đánh dấu.
- **Download RTF / Print**: Tải báo cáo điểm định dạng `.rtf` hoặc in trực tiếp qua trình duyệt.

### 5.2. History & Saved Sessions
- **Tab Score History**: Lưu toàn bộ lịch sử thi, cho phép mở lại báo cáo chi tiết (`Report`), tải `RTF`, hoặc xuất toàn bộ bảng lịch sử sang **CSV / XML / JSON**.
- **Tab Saved Sessions**: Khi có phiên làm bài đã lưu, một thanh thông báo màu vàng sẽ xuất hiện ở trang chủ. Vào tab này và nhấn **`Resume`** để làm tiếp đúng vị trí và thời gian còn lại.

---

## 6. Cổng Quản Trị (`/admexam`)

Truy cập **`/admexam`** và đăng nhập bằng **tài khoản Google được cấp quyền Admin** (`ADMIN_GOOGLE_EMAILS` trong `.env` hoặc tài khoản có role `admin`) hoặc **mật khẩu quản trị Local** (`ADMIN_PASSWORD` trong `.env` hoặc mật khẩu đã đổi trong phần Cài đặt — dùng dự phòng khi OAuth gặp lỗi). Giao diện gồm 4 tab:

### 6.1. Tab Quản lý Đề thi
- **Thêm đề thi (`.vcex` / `.json`)**: Tải lên gói đề mới từ máy tính.
- **Quét lại thư mục**: Nạp các tệp `.vcex`/`.json` chép trực tiếp vào `./data/exams` trên server.
- **Bật / Tắt đề thi**: Ẩn hoặc hiện đề thi trên trang chủ `/` (khi tắt, thí sinh không thấy và không thể bắt đầu đề đó).
- **Quyền truy cập (`Public` / `Cần Login` / `VIP / Giới hạn`)**: Phân quyền nhanh từng bộ đề cho khách, user đã đăng nhập, hoặc tài khoản `vip`.
- **Mật khẩu đề thi (`Mật khẩu`)**:
  - Đặt mật khẩu riêng cho từng đề (được hash bằng Argon2id); các đề đang có mật khẩu sẽ hiện badge `🔒 MK`.
  - Nhấn **Xóa mật khẩu (Null)** để cho phép thí sinh vào thi không cần mật khẩu.
- **Props / Rename / Del**: Xem chi tiết (hiển thị tên tệp ngắn gọn), đổi tên đề, hoặc xóa đề.

### 6.2. Tab Quản lý User
- Xem danh sách người dùng đã đăng nhập bằng **Google** hoặc **Email/Mật khẩu Local**.
- Nâng/hạ `Role` (`user` ↔ `vip` ↔ `admin`), **Khóa / Mở khóa** tài khoản, hoặc tạo nhanh tài khoản User Local dự phòng. (Chỉ user `admin` hoặc email trong `ADMIN_GOOGLE_EMAILS` mới vào được `/admexam` qua OAuth.)

### 6.3. Tab Cài đặt & Phân quyền (`Options & Classroom Administration`)
- **General & Exam Behavior**: Cấu hình xáo trộn mặc định cho Training Mode, bật/tắt `Previous & Review`, `Show Answer`, `Pause`, `View Answers`, `Calculator`, giao diện màu, cỡ chữ, và Export/Import Language JSON.
- **Administrative & Password Protection**:
  - Ẩn số thứ tự đề/câu gốc, khóa xóa lịch sử, khóa đổi Exam Mode, khóa tắt Timer, khóa xem Properties, khóa in Score Report.
  - Đặt hoặc đổi mật khẩu Admin (Argon2id), bật yêu cầu mật khẩu Admin khi bắt đầu thi hoặc xem lịch sử.
  - Bật/tắt **Yêu cầu User đăng nhập để vào thi** và **Cho phép User đăng nhập Email/Mật khẩu dự phòng** (hữu ích khi Google OAuth chưa cấu hình hoặc gặp sự cố).

### 6.4. Tab Lịch sử & Phiên thi
- Xem toàn bộ lịch sử thi của mọi học viên, tải RTF, xóa lịch sử hoặc xóa các phiên đang lưu.

> **Cấu hình Đăng nhập Google:** Trên Google Cloud Console tạo OAuth 2.0 Client ID (Web application) với Redirect URI `https://training.tpa-space.site/api/auth/google/callback`, sau đó điền `GOOGLE_CLIENT_ID`, `GOOGLE_CLIENT_SECRET` và `ADMIN_GOOGLE_EMAILS` (danh sách email Google có quyền vào `/admexam`, cách nhau bởi dấu phẩy) vào `~/vce-web/.env` rồi chạy `sudo docker compose up -d vce-web`. Nếu Google OAuth gặp lỗi, luôn có thể đăng nhập bằng **tài khoản Admin Local** ngay trong modal Đăng nhập hoặc tại `/admexam`.

---

## 7. Định Dạng Gói Đề Mở `.vcex` & `.json` (Tự Tạo Đề Mới)

Một tệp `.vcex` là tệp **ZIP** chuẩn có cấu trúc:

```text
my-exam.vcex
├── exam.json
└── assets/               # Tùy chọn: ảnh PNG, JPG, SVG cho câu hỏi đồ họa & Exhibit
    ├── topology.svg
    └── exhibit1.png
```

Nếu đề không có ảnh đính kèm, bạn có thể tải lên trực tiếp tệp **`.json`**. Xem sẵn 2 tệp mẫu trong thư mục `sample_exams/`:
- `sample_exams/sample_exam.json`
- `sample_exams/sample_exam.vcex`

> Tham khảo thêm cấu trúc đầy đủ của cả 9 dạng câu hỏi tại [model.rs](crates/vce-core/src/model.rs) và [parser.rs](crates/vce-core/src/parser.rs).

---

## 8. Lệnh Vận Hành Docker Trên Server `192.168.1.5`

Thao tác tại thư mục `~/vce-web` (container chạy múi giờ `Asia/Ho_Chi_Minh` GMT+7, mount `./crates/vce-server/static` vào `/app/static` qua `STATIC_DIR`):

```bash
cd ~/vce-web

# Kiểm tra trạng thái, healthcheck & giờ hệ thống trong container
sudo docker ps --filter name=vce-web
sudo docker exec vce-web date

# Xem logs real-time
sudo docker logs -f vce-web

# Sửa HTML/CSS/JS: chỉ cần chép file mới vào ~/vce-web/crates/vce-server/static/ (áp dụng ngay, không cần rebuild)

# Sửa code Rust: rebuild nhanh nhờ BuildKit cache dependencies
sudo docker compose up -d --build vce-web

# Sao lưu CSDL và kho đề thi
tar -czf vce-backup-$(date +%F).tar.gz data/
```
