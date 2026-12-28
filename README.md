# 오버레이 플레이어

게임이나 작업 화면 위에 넷플릭스 · 유튜브 · 쿠팡플레이를 겹쳐 보는 Windows용 플레이어입니다.
창을 고정하면 테두리가 사라지고 클릭이 아래 화면으로 통과해서, 영상을 틀어 둔 채 하던 일을 계속할 수 있습니다.

![검은사막 화면 위에 영상을 투명하게 겹쳐 고정한 모습](docs/overlay.jpg)

## 주요 기능

- **항상 위 + 클릭 통과**: `Ctrl+Alt+L` 로 고정하면 영상만 남고 마우스는 아래 프로그램으로 전달됩니다.
- **투명도 조절**: 20~100% 사이에서 10%씩 바꿉니다.
- **단축키로 조작**: 다른 프로그램을 쓰는 중에도 재생/정지, 10초 이동, 다음 화, 오프닝 건너뛰기가 됩니다.
- **창 크기 · 위치**: `Ctrl+Alt+휠` 로 크기를 바꾸고, 방향키로 조금씩 옮기거나 화면 끝에 붙입니다.
- **사이트 추가**: 원하는 영상 사이트를 주소로 추가하고 순서를 바꿀 수 있습니다.

![시작 화면](docs/home.png)

## 설치

1. [Releases](https://github.com/cksrlcks/overlay-player/releases/latest) 에서 `overlay-player.exe` 를 받습니다.
2. 설치 과정 없이 바로 실행합니다.

- Windows 10 · 11 (64비트)과 [WebView2 런타임](https://developer.microsoft.com/microsoft-edge/webview2/)이 필요합니다. Windows 11 에는 기본으로 들어 있습니다.
- 실행할 때 관리자 권한을 묻습니다. 관리자 권한으로 실행된 게임 위에서도 단축키와 휠을 받기 위해서입니다.
- 코드 서명을 하지 않아 "Windows의 PC 보호" 창이 뜰 수 있습니다. **추가 정보 → 실행** 을 누르면 됩니다.
- 전체화면(독점) 게임 위에는 보이지 않을 수 있습니다. 게임을 **테두리 없는 창 모드**로 바꿔 주세요.

## 기본 단축키

| 기능 | 키 |
|---|---|
| 재생 / 정지 | `Ctrl+Alt+P`, `F13` |
| 10초 뒤로 / 앞으로 | `Ctrl+Alt+<` / `Ctrl+Alt+>` |
| 오프닝 건너뛰기 | `Ctrl+Alt+S`, `F14` |
| 다음 화 | `Ctrl+Alt+N`, `F15` |
| 화면 고정 + 클릭 통과 | `Ctrl+Alt+L` |
| 창 크게 / 작게 | `Ctrl+Alt+=` / `Ctrl+Alt+-`, `Ctrl+Alt+휠` |
| 투명하게 / 불투명하게 | `Ctrl+Alt+[` / `Ctrl+Alt+]` |
| 조금씩 이동 | `Ctrl+Alt+방향키` (누르고 있으면 계속 이동) |
| 화면 끝으로 이동 | `Ctrl+Alt+Shift+방향키` |

`Ctrl+Alt+휠` 을 뺀 모든 키는 **설정 → 키 설정** 에서 바꿀 수 있습니다. 한 기능에 여러 키를 연결할 수도 있습니다.

![키 설정 화면](docs/settings.png)

## 개발

[Rust](https://rustup.rs) 와 Visual Studio Build Tools(C++)가 필요합니다. 화면은 빌드 도구 없는 HTML · CSS · JS 라 Node.js 는 테스트할 때만 씁니다.

```powershell
# 실행 (관리자 권한 없이)
$env:__COMPAT_LAYER = "RunAsInvoker"; cargo run

# 테스트
cargo test
node --test src/overlay.test.mjs

# 배포용 빌드 → target/release/overlay-player.exe
cargo build --release
```

`ui/` 파일은 실행 파일에 포함되므로, 고친 뒤에는 앱을 다시 실행해야 반영됩니다.

| 위치 | 내용 |
|---|---|
| `src/main.rs` | 창 · 메뉴 · 단축키 동작 |
| `src/keys.rs`, `src/sites.rs` | 키와 사이트 목록, 저장 |
| `src/overlay.js` | 영상 사이트에 넣는 스크립트 |
| `ui/` | 시작 화면과 설정 화면 |

---

스크린샷의 영상은 [Big Buck Bunny](https://peach.blender.org/) (© Blender Foundation, [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/)) 이고, 배경은 [검은사막 Steam 상점](https://store.steampowered.com/app/582660/)의 공식 스크린샷 (© Pearl Abyss Corp. All Rights Reserved.) 입니다.
검은사막 · 넷플릭스 · 유튜브 · 쿠팡플레이의 이름과 로고, 이미지는 각 회사의 자산이며, 이 프로그램은 해당 회사와 관련이 없고 공식 승인을 받지 않았습니다.
