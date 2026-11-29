# Hướng Dẫn Sử Dụng VCE Web Simulator (`vce-web`)

Tài liệu hướng dẫn sử dụng đầy đủ cho người thi, người tạo đề và quản trị viên vận hành ứng dụng **VCE Web Simulator** (phiên bản web viết bằng Rust + SQLite + Docker).

---

## 1. Truy Cập Ứng Dụng

- **URL trên mạng nội bộ:** `http://192.168.1.5:8080`
- **Health check API:** `GET http://192.168.1.5:8080/healthz` → trả về `{"status":"ok"}`
- Khi khởi chạy lần đầu, hệ thống tự động tạo bộ đề mẫu **`VCE Web Simulator — Full Feature Showcase (9 Question Types)`** (`VCE-RUST-101`) để bạn trải nghiệm ngay toàn bộ các dạng câu hỏi.

---

## 2. Giao Diện Quản Lý Đề Thi (Exam List)

Trên thanh điều hướng trên cùng gồm có:
- **Danh sách đề (`Exam List`)**: Xem, thêm, đổi tên, xem thuộc tính hoặc bắt đầu làm bài thi.
- **Lịch sử & Phiên lưu (`History & Sessions`)**: Xem kết quả các lần thi trước và khôi phục bài thi đang làm dở.
- **Tùy chọn (`Options`)**: Cấu hình giao diện, hành vi làm bài và chế độ quản trị lớp học.
- **Nút Admin (`🔓 Admin` / `🔒 Unlock Admin`)**: Đăng nhập quyền quản trị khi hệ thống được bật mật khẩu Argon2id.
- **Chọn ngôn ngữ nhanh**: Chuyển đổi tức thì giữa `Tiếng Việt`, `English`, `Deutsch`, `Français`, `Русский`.

### Các thao tác với đề thi
1. **Thêm đề thi mới**: Nhấn **`+ Thêm đề (.vcex / .json)`** và chọn tệp `.vcex` hoặc `.json` từ máy tính.
2. **Quét lại thư mục máy chủ**: Nếu bạn chép trực tiếp tệp `.vcex` vào thư mục `./data/exams` trên server `192.168.1.5`, nhấn **`Quét lại thư mục`** để hệ thống nạp vào danh sách.
3. **Xem thông tin đề (`Props`)**: Hiển thị mã đề, loại đề (`standard` / `case_study`), số lượng câu hỏi, số section, số Case Study, điểm đạt (`Passing Score`) và thời gian mặc định.
4. **Đổi tên (`Rename`) / Xóa (`Del`)**: Đổi tiêu đề hiển thị hoặc gỡ đề khỏi danh sách.

---

## 3. Bắt Đầu Làm Bài Thi (Start Examination)

Nhấn **`Start`** trên một đề thi để mở hộp thoại cấu hình:

1. **Candidate Name**: Nhập tên thí sinh (sẽ xuất hiện trên Score Report và History).
2. **Chọn 1 trong 5 chế độ lấy câu hỏi (Exam Mode)**:
   - **Take selected exam (all questions)**: Làm toàn bộ câu hỏi (bắt buộc đối với đề `case_study`).
   - **Take questions from selected sections**: Chỉ chọn các Section muốn ôn tập.
   - **Take N questions**: Lấy `N` câu hỏi (sẽ chọn ngẫu nhiên nếu bật *Randomize questions* trong Options).
   - **Take range from N to M**: Làm theo khoảng thứ tự câu từ `N` đến `M`.
   - **Answered incorrectly at least N time(s)**: Chỉ lọc những câu mà thí sinh này đã trả lời sai từ `N` lần trở lên trên bộ đề đó.
3. **Training Mode (instant feedback)**:
   - Khi bật, mỗi lần nhấn **Next**, hệ thống kiểm tra đáp án ngay lập tức: hiện giải thích nếu sai (và giữ bạn ở lại câu đó) hoặc báo đúng và chuyển câu tiếp theo.
4. **Timer On & Thời gian**: Bật/tắt đồng hồ đếm ngược và tùy chỉnh số phút làm bài.

Nhấn **`Begin Exam`** để vào phòng thi.

---

## 4. Hướng Dẫn Thao Tác Trong Phòng Thi & 9 Dạng Câu Hỏi

### 4.1. Thanh điều khiển & Phím tắt
| Nút chức năng | Phím tắt | Mô tả |
| :--- | :--- | :--- |
| **Mark** | `Alt + M` | Đánh dấu câu hỏi để kiểm tra lại sau. |
| **Previous / Next** | `Alt + P` / `Alt + N` | Chuyển về câu trước hoặc sang câu kế tiếp (`Finish ✓` ở câu cuối). |
| **Show Answer** | `Ctrl + S` | Chấm thử câu hiện tại và xem giải thích (`Explanation`) ngay lập tức. |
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

## 6. Cấu Hình Hệ Thống & Chế Độ Quản Trị (Options)

Vào mục **`Options`** để tùy chỉnh:

- **General & Exam Behavior**:
  - Bật mặc định xáo trộn câu hỏi (`Randomize questions`) / xáo trộn đáp án (`Randomize choices`).
  - Bật/tắt các nút `Previous & Review`, `Show Answer`, `Pause`, `View Answers`, `Calculator`.
  - Chọn giao diện màu (**Classic Blue**, **Clean Light**, **Dark Mode**, **High Contrast**) và cỡ chữ mặc định.
  - **Export / Import Language JSON**: Xuất file JSON mẫu để tự dịch giao diện sang ngôn ngữ tùy chỉnh và nhập lại vào hệ thống.
- **Administrative & Password Protection (Chế độ phòng thi / lớp học)**:
  - Ẩn cột tên tệp nguồn (`Do not show Filename column`).
  - Ẩn tên đề thật và số thứ tự câu gốc (`Do not show real exam & question number`).
  - Khóa xóa lịch sử, khóa sửa danh sách đề, khóa đổi Exam Mode, khóa tắt Timer, khóa xem Properties, khóa in Score Report.
  - **Enable Administrator Password (Argon2id)**: Đặt mật khẩu quản trị. Khi bật, mọi thay đổi trong `Options` và các thao tác bị hạn chế sẽ yêu cầu mở khóa qua nút **`🔒 Unlock Admin`** trên thanh trên cùng; có thể bật thêm yêu cầu mật khẩu khi bắt đầu thi hoặc xem lịch sử.

---

## 7. Định Dạng Gói Đề Mở `.vcex` (Tự Tạo Đề Mới)

Một tệp `.vcex` là tệp **ZIP** chuẩn có cấu trúc:

```text
my-exam.vcex
├── exam.json
└── assets/               # Tùy chọn: ảnh PNG, JPG, SVG cho câu hỏi đồ họa & Exhibit
    ├── topology.svg
    └── exhibit1.png
```

Ngoài ra, bạn có thể tải trực tiếp tệp **`exam.json`** (không cần nén ZIP nếu đề không có ảnh đính kèm).

### Ví dụ tối thiểu `exam.json`
```json
{
  "schema_version": "1.0",
  "exam_number": "DEMO-001",
  "title": "Demo Practice Exam",
  "description": "Sample JSON exam",
  "exam_type": "standard",
  "passing_score": 700,
  "time_limit_minutes": 30,
  "sections": [
    { "id": "sec-1", "title": "Core Concepts" }
  ],
  "case_studies": [],
  "questions": [
    {
      "id": "q1",
      "section_id": "sec-1",
      "prompt_html": "<p>HTTPS sử dụng cổng TCP mặc định nào?</p>",
      "explanation_html": "<p>HTTPS dùng cổng 443.</p>",
      "points": 1,
      "kind": {
        "type": "multiple_choice",
        "choices": [
          { "id": "a", "text_html": "80" },
          { "id": "b", "text_html": "443" }
        ],
        "correct_ids": ["b"],
        "multi_select": false,
        "allow_shuffle": true
      }
    }
  ]
}
```
> Tham khảo thêm cấu trúc đầy đủ của cả 9 dạng câu hỏi tại [model.rs](crates/vce-core/src/model.rs) và [parser.rs](crates/vce-core/src/parser.rs).

---

## 8. Lệnh Vận Hành Docker Trên Server `192.168.1.5`

Kết nối SSH tới máy chủ theo [SSH_CONNECTION.md](../SSH_CONNECTION.md) và thao tác tại thư mục `~/vce-web`:

```bash
cd ~/vce-web

# Kiểm tra trạng thái & healthcheck
sudo docker ps --filter name=vce-web

# Xem logs real-time
sudo docker logs -f vce-web

# Khởi động lại container (dữ liệu SQLite và đề thi vẫn giữ nguyên trong ./data)
sudo docker compose restart

# Cập nhật mã nguồn và build lại image
sudo docker compose up -d --build

# Sao lưu CSDL và kho đề thi
tar -czf vce-backup-$(date +%F).tar.gz data/
```
