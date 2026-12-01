"""Writes the v1.1 vs v2 performance report (GM2-PERF-001) as HTML next to the technical report;
docs/build_pdf.py turns it into a PDF.

    python -I bench/compare/report.py
    python -I ../gaeunmemo/docs/build_pdf.py perf.html GaeunMemo_v1_v2_Performance_Report.pdf
"""
import html
import json
import statistics
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent
RES = ROOT / "bench" / "results"
DOCS = ROOT.parent / "gaeunmemo" / "docs"
FINAL = RES / "compare_v11_v2.jsonl"
ROUND1 = RES / "compare_v11_v2_round1.jsonl"
LIVE = RES / "compare_live.json"
STATIC = RES / "compare_static.json"
CASES = [("0", "트레이만"), ("1", "메모 1개"), ("10", "메모 10개"), ("50", "메모 50개"), ("1-pic", "사진 10장 메모 1개")]
V1C, V2C = "#C2410C", "#534AB7"


def load(p):
    return [json.loads(l) for l in p.read_text(encoding="utf-8").splitlines() if l.strip()] if p.exists() else []


def med(vals):
    v = [x for x in vals if isinstance(x, (int, float))]
    return statistics.median(v) if v else None


def rng(vals):
    v = [x for x in vals if isinstance(x, (int, float))]
    return (min(v), max(v)) if v else (None, None)


def get(r, path):
    for k in path.split("."):
        if r is None:
            return None
        r = r.get(k) if isinstance(r, dict) else None
    return r


def stat(rows, app, label, path):
    vals = [get(r, path) for r in rows if r["app"] == app and r["label"] == label]
    return med(vals), rng(vals), len([v for v in vals if isinstance(v, (int, float))])


def f(v, d=1):
    if v is None:
        return "—"
    if abs(v) >= 1000:
        return f"{v:,.0f}"
    return f"{v:.{d}f}"


def cell(rows, app, label, path, d=1, show_range=True):
    m, (lo, hi), n = stat(rows, app, label, path)
    if m is None:
        return "—"
    if show_range and n > 1 and lo != hi:
        return f"<b>{f(m, d)}</b> <span class='rg'>({f(lo, d)}–{f(hi, d)})</span>"
    return f"<b>{f(m, d)}</b>"


def ratio(a, b):
    if a is None or b is None or b == 0:
        return "—"
    r = a / b
    return f"{r:,.0f}배" if r >= 10 else f"{r:.1f}배"


def bars(title, unit, pairs, d=1):
    """pairs: [(case name, v1 value, v2 value)] → paired horizontal bars (linear scale)."""
    w, lab, rowh = 640, 120, 30
    top = max([x for _, a, b in pairs for x in (a, b) if x is not None] + [1e-9])
    h = 22 + rowh * len(pairs) + 16
    out = [f'<svg viewBox="0 0 {w} {h}" width="100%" xmlns="http://www.w3.org/2000/svg" font-family="Malgun Gothic" font-size="10">',
           f'<text x="0" y="12" font-weight="700" font-size="11">{html.escape(title)}</text>',
           f'<rect x="{w - 170}" y="3" width="10" height="10" fill="{V1C}"/><text x="{w - 156}" y="12">v1.1</text>',
           f'<rect x="{w - 110}" y="3" width="10" height="10" fill="{V2C}"/><text x="{w - 96}" y="12">v2</text>']
    span = w - lab - 90
    for i, (name, a, b) in enumerate(pairs):
        y = 22 + i * rowh
        out.append(f'<text x="0" y="{y + 15}">{html.escape(name)}</text>')
        for j, (v, c) in enumerate(((a, V1C), (b, V2C))):
            if v is None:
                continue
            bw = max(1.5, span * v / top)
            yy = y + 2 + j * 12
            out.append(f'<rect x="{lab}" y="{yy}" width="{bw:.1f}" height="10" fill="{c}"/>')
            out.append(f'<text x="{lab + bw + 4:.1f}" y="{yy + 9}">{f(v, d)} {unit}</text>')
    out.append("</svg>")
    return "\n".join(out)


def main():
    rows = load(FINAL)
    r1 = load(ROUND1)
    live = json.loads(LIVE.read_text(encoding="utf-8-sig")) if LIVE.exists() else []
    static = json.loads(STATIC.read_text(encoding="utf-8")) if STATIC.exists() else {}
    runs = max((r.get("run", 0) for r in rows), default=-1) + 1
    cpm = med([r.get("cycles_per_ms") for r in rows])

    def m(app, label, path):
        return stat(rows, app, label, path)[0]

    # ---------------- summary numbers
    mem = {lab: (m("v1.1", lab, "settled.private_mb"), m("v2", lab, "settled.private_mb")) for lab, _ in CASES}
    st = {lab: (m("v1.1", lab, "startup_ready_ms"), m("v2", lab, "startup_ready_ms")) for lab, _ in CASES}
    ty = {lab: (m("v1.1", lab, "typing_cpu_pct"), m("v2", lab, "typing_cpu_pct")) for lab, _ in CASES}
    idle = {lab: (m("v1.1", lab, "idle_cpu_pct"), m("v2", lab, "idle_cpu_pct")) for lab, _ in CASES}

    summary_rows = []
    for lab, name in CASES:
        a, b = mem[lab]
        summary_rows.append(f"<tr><td>{name}</td><td class='num'>{f(a)} MB</td><td class='num'>{f(b)} MB</td><td class='num'><b>{ratio(a, b)}</b></td>"
                            f"<td class='num'>{f(st[lab][0], 0) + ' ms' if st[lab][0] else '—'}</td><td class='num'>{f(st[lab][1], 0) + ' ms' if st[lab][1] else '—'}</td><td class='num'><b>{ratio(*st[lab])}</b></td>"
                            f"<td class='num'>{f(ty[lab][0]) + ' %' if ty[lab][0] else '—'}</td><td class='num'>{f(ty[lab][1], 2) + ' %' if ty[lab][1] else '—'}</td></tr>")

    # ---------------- full table per metric
    metrics = [
        ("시작: 마지막 메모 내용 준비 (ms)", "startup_ready_ms", 0),
        ("시작: v1.1 첫 그림 프레임 (ms)", "startup_painted_ms", 0),
        ("개인 메모리 (MB)", "settled.private_mb", 1),
        ("작업 집합 (MB)", "settled.ws_mb", 1),
        ("프로세스 수", "settled.processes", 0),
        ("핸들", "settled.handles", 0),
        ("GDI 개체", "settled.gdi", 0),
        ("USER 개체", "settled.user", 0),
        ("유휴 CPU (%, 60 s)", "idle_cpu_pct", 3),
        ("타이핑 CPU (%, 30 s)", "typing_cpu_pct", 2),
        ("타이핑한 글자 수", "typed_chars", 0),
    ]
    full = []
    for lab, name in CASES:
        full.append(f"<tr class='grp'><td colspan='3'>{name}</td></tr>")
        for title, path, d in metrics:
            a, b = cell(rows, "v1.1", lab, path, d), cell(rows, "v2", lab, path, d)
            if a == "—" and b == "—":
                continue
            full.append(f"<tr><td>{title}</td><td class='num'>{a}</td><td class='num'>{b}</td></tr>")

    # ---------------- latency
    lat_rows = []
    for lab, name in CASES[1:]:
        v1 = [r.get("key_latency") for r in rows if r["app"] == "v1.1" and r["label"] == lab and r.get("key_latency")]
        v2 = [r.get("key_latency") for r in rows if r["app"] == "v2" and r["label"] == lab and r.get("key_latency")]
        if not v1 and not v2:
            continue
        g = lambda xs, k: med([x.get(k) for x in xs])
        lat_rows.append(f"<tr><td>{name}</td><td class='num'>{f(g(v1, 'handler_p50'), 2)} / {f(g(v1, 'handler_p95'), 2)}</td><td class='num'>{f(g(v1, 'frame_p50'), 2)} / {f(g(v1, 'frame_p95'), 2)}</td>"
                        f"<td class='num'>{f(g(v2, 'handler_p50'), 2)} / {f(g(v2, 'handler_p95'), 2)}</td><td class='num'>{f(g(v2, 'paint_p50'), 2)} / {f(g(v2, 'paint_p95'), 2)}</td></tr>")

    # ---------------- v1.1 per process (1 note, first run)
    pp = ""
    one = [r for r in rows if r["app"] == "v1.1" and r["label"] == "1"]
    if one:
        per = one[0]["settled"].get("per_process", [])
        pp = "".join(f"<tr><td>{html.escape(p['exe'])}</td><td class='num'>{p['private_mb']:.1f}</td><td class='num'>{p['ws_mb']:.1f}</td><td class='num'>{p['handles']}</td><td class='num'>{p['threads']}</td><td class='num'>{p['gdi']}</td><td class='num'>{p['user']}</td></tr>" for p in per)

    # ---------------- consistency with round 1
    cons = []
    for lab, name in CASES:
        for app in ("v1.1", "v2"):
            a = stat(r1, app, lab, "settled.private_mb")[0]
            b = stat(rows, app, lab, "settled.private_mb")[0]
            sa = stat(r1, app, lab, "startup_ready_ms")[0]
            sb = stat(rows, app, lab, "startup_ready_ms")[0]
            ta = stat(r1, app, lab, "typing_cpu_pct")[0]
            tb = stat(rows, app, lab, "typing_cpu_pct")[0]
            cons.append(f"<tr><td>{name}</td><td>{app}</td><td class='num'>{f(a)} → {f(b)}</td><td class='num'>{f(sa, 0)} → {f(sb, 0)}</td><td class='num'>{f(ta, 2)} → {f(tb, 2)}</td></tr>")

    # ---------------- live
    live_rows = []
    for app in ("v1.1", "v2"):
        xs = [x for x in live if x["app"] == app]
        if not xs:
            continue
        g = lambda k: med([x[k] for x in xs])
        live_rows.append(f"<tr><td>{app}</td><td class='num'>{f(g('processes'), 0)}</td><td class='num'>{f(g('private_mb'))}</td><td class='num'>{f(g('ws_mb'))}</td><td class='num'>{f(g('handles'), 0)}</td><td class='num'>{f(g('threads'), 0)}</td><td class='num'>{f(g('gdi'), 0)} / {f(g('user'), 0)}</td><td class='num'>{f(g('idle_cpu_pct'), 3)}</td></tr>")

    charts = [
        bars("개인 메모리 (MB, 중앙값)", "MB", [(n, *mem[l]) for l, n in CASES]),
        bars("시작 시간: 마지막 메모 내용이 준비될 때까지 (ms, 중앙값)", "ms", [(n, *st[l]) for l, n in CASES if st[l][0] or st[l][1]], 0),
        bars("타이핑 중 CPU (%, 초당 ≈16.7자, 중앙값)", "%", [(n, *ty[l]) for l, n in CASES if ty[l][0] or ty[l][1]], 1),
        bars("유휴 CPU (%, 60 s, 중앙값)", "%", [(n, *idle[l]) for l, n in CASES], 2),
    ]

    s = static
    disk = ""
    if s:
        disk = f"""<table><caption>표 5. 설치·배포 크기 <span class="M">측정</span></caption>
<thead><tr><th style="width:40%">항목</th><th class="num">v1.1</th><th class="num">v2</th></tr></thead><tbody>
<tr><td>실행 파일</td><td class="num">{s['v1_exe']:,} B</td><td class="num">{s['v2_exe']:,} B</td></tr>
<tr><td>설치 파일 (NSIS)</td><td class="num">{s['v1_setup']:,} B</td><td class="num">{s['v2_setup']:,} B</td></tr>
<tr><td>설치 폴더</td><td class="num">{s['v1_dir_mb']} MB</td><td class="num">{s['v2_dir_mb']} MB</td></tr>
<tr><td>필요한 런타임</td><td>WebView2 (Windows 공용, 이 PC {s['webview2_mb']} MB). C 런타임은 Windows 기본 UCRT</td><td>없음 (C 런타임을 exe에 포함)</td></tr>
<tr><td>앱이 만드는 브라우저 캐시</td><td class="num">{s['v1_webview_data_mb']} MB</td><td class="num">없음</td></tr>
<tr><td>데이터 폴더 (지금 사용 중)</td><td class="num">{s['v1_data_mb']} MB</td><td class="num">{s['v2_data_mb']} MB (매일 백업 7개 포함)</td></tr>
</tbody></table>"""

    doc = f"""<!doctype html>
<html lang="ko"><head><meta charset="utf-8">
<title>GaeunMemo v1.1 대 v2 성능 비교 보고서</title>
<link rel="stylesheet" href="report.css">
<style>
@page {{ @top-left {{ content: "GaeunMemo v1.1 대 v2 — 성능 비교 보고서"; }} @top-right {{ content: "GM2-PERF-001 · Rev 1.0 · 2026-11-17"; }} @bottom-left {{ content: "통제 측정 {runs}회 번갈아 · 실사용 측정"; }} }}
.rg {{ color: #666; font-size: 7.4pt; }}
tr.grp td {{ background: #E9E7F7 !important; font-weight: 700; }}
.kpi {{ display: grid; grid-template-columns: repeat(4, 1fr); gap: 5pt; margin: 6pt 0; }}
.kpi div {{ border: 0.6pt solid #b9b4e6; border-radius: 3pt; padding: 5pt 6pt; background: #F7F6FD; }}
.kpi b {{ display: block; font-size: 15pt; color: #2d2a4a; }}
.kpi span {{ font-size: 7.8pt; color: #444; }}
svg {{ margin: 3pt 0 8pt; }}
</style></head><body>
<section class="cover">
  <div class="band"></div>
  <h1>GaeunMemo v1.1 대 v2<br>성능 비교 보고서</h1>
  <div class="sub">같은 PC · 같은 시험 데이터 · 같은 시나리오로 두 버전을 번갈아 측정한 결과</div>
  <table><tbody>
    <tr><th style="width:24%">문서 번호</th><td>GM2-PERF-001</td><th style="width:16%">개정</th><td>Rev 1.0 (2026-11-17)</td></tr>
    <tr><th>비교 대상</th><td colspan="3"><b>v1.1</b> 1.1.0 — Tauri 2.12.5 + WebView2 157.0.4341.46 (Chromium) · <b>v2</b> 2.0.0-p7 — Rust + Win32(GDI, RichEdit 5.0, SQLite)</td></tr>
    <tr><th>측정 환경</th><td colspan="3">AMD Ryzen AI 5 435 (논리 CPU 12개), RAM 16 GB, Windows 11 Home 10.0.26200, 2560×1600 @150 %, 단일 모니터</td></tr>
    <tr><th>관련 문서</th><td colspan="3">GM2-TDR-001 기술 보고서 Rev 3.5 (13장 성능, 13.11절 P6)</td></tr>
  </tbody></table>
  <div class="abstract"><h3>요약</h3>
  <div class="kpi">
    <div><b>{ratio(*mem['1'])} 적음</b><span>메모 1개 개인 메모리<br>{f(mem['1'][0])} MB → {f(mem['1'][1])} MB</span></div>
    <div><b>{ratio(*mem['50'])} 적음</b><span>메모 50개 개인 메모리<br>{f(mem['50'][0])} MB → {f(mem['50'][1])} MB</span></div>
    <div><b>{ratio(*st['10'])} 빠름</b><span>메모 10개 시작<br>{f(st['10'][0], 0)} ms → {f(st['10'][1], 0)} ms</span></div>
    <div><b>{ratio(*ty['1'])} 적음</b><span>타이핑 중 CPU (메모 1개)<br>{f(ty['1'][0])} % → {f(ty['1'][1], 2)} %</span></div>
  </div>
  <p>두 버전을 같은 PC에서 같은 시험 데이터(본문 ≈1 KB 서식 메모 0·1·10·50개, 4000×3000 사진 10장이 든 메모)로 {runs}회씩 번갈아 쟀다. v2는 모든 경우에 <b>프로세스 1개</b>, 개인 메모리 2–4 MB이고, v1.1은 메모 창이 하나라도 있으면 WebView2(Chromium) 프로세스 6개가 붙어 <b>프로세스 7개</b>, 100 MB 이상이며 메모 수에 따라 늘어난다(50개 {f(mem['50'][0])} MB). 시작은 메모 50개에서 v1.1 {f(st['50'][0] / 1000 if st['50'][0] else None)} s 대 v2 {f(st['50'][1], 0)} ms. 메모 창이 떠 있기만 해도 v1.1은 Chromium의 그리기·합성 때문에 유휴 CPU를 쓰고(메모 1개 {f(idle['1'][0], 2)} %), v2는 0 %다. 키 하나의 처리 시간은 두 버전 모두 수 ms 이내로 체감 차이는 작지만, 그 일을 하는 데 드는 CPU는 v1.1이 약 {ratio(*ty['1'])}다. 예외는 <b>트레이만</b> 떠 있을 때다: v1.1은 창이 없으면 WebView2를 띄우지 않아 {f(mem['0'][0])} MB로 v2({f(mem['0'][1])} MB)보다 조금 작다 — v2는 이때도 저장소(SQLite)를 열어 둔다.</p>
  </div>
</section>

<h2 id="s1"><span class="no">1.</span>한눈에 보기</h2>
<table><caption>표 1. 핵심 비교 (중앙값, {runs}회) <span class="M">측정</span></caption>
<thead><tr><th style="width:15%">경우</th><th class="num">v1.1 메모리</th><th class="num">v2 메모리</th><th class="num">차이</th><th class="num">v1.1 시작</th><th class="num">v2 시작</th><th class="num">차이</th><th class="num">v1.1 타이핑 CPU</th><th class="num">v2 타이핑 CPU</th></tr></thead>
<tbody>{''.join(summary_rows)}</tbody></table>
{charts[0]}
{charts[1]}
{charts[2]}
{charts[3]}

<h2 id="s2" style="break-before:page"><span class="no">2.</span>측정 방법</h2>
<ul>
<li><b>v1.1</b>: 설치본은 건드리지 않고, v1.1 소스(1.1.0)를 임시 폴더에 복사해 <b>측정용으로만</b> 고친 빌드를 썼다. 바꾼 것: 앱 ID(<code>com.gaeunmemo.bench</code> — 실행 중인 v1.1과 단일 실행·WebView2 폴더가 섞이지 않게), 자동 실행·트레이 끔, 시험 창을 화면 밖(−15000)에 두기, 화면 밖 창도 Chromium이 보이는 창처럼 계속 그리게(<code>CalculateNativeWinOcclusion</code> 끔 — 실제 사용에서 보이는 메모 창과 같은 상태), 시점 표시(내용 준비·첫 프레임)와 타이핑 장치. 데이터는 <code>APPDATA</code>를 시험 폴더로 돌려 v1.1 자신의 저장 코드로 읽고 썼다. 그리기·저장·WebView2 설정(GPU 끔 등)은 v1.1 그대로.</li>
<li><b>v2</b>: 설치본과 같은 소스의 릴리스 빌드, <code>--mode p6bench</code>(앱과 같은 시작 경로, 화면 밖 창, 포커스 없음).</li>
<li><b>시나리오</b>: 트레이만(v1.1은 로그온 자동 실행처럼 <code>--autostart</code> — 손으로 실행하면 목록 창을 연다), 열린 메모 1·10·50개(같은 본문 ≈1 KB, 굵게·기울임·목록 포함), 사진 10장(4000×3000 JPEG, 1.16 MB씩)이 이미 저장된 메모 1개. 시작 → 8 s 안정 → 메모리·개체 → 유휴 60 s → 타이핑 30 s(초당 ≈16.7자, 24자마다 줄바꿈, 같은 문장).</li>
<li><b>순서</b>: 경우마다 v1.1·v2를 번갈아(회차마다 순서도 바꿈) {runs}회. 첫 실행 전 두 앱 모두 한 번 데워 둠(기록 안 함). 이 PC는 같은 빌드도 빠른 상태와 느린 상태가 섞여 나오므로(기술 보고서 13.2절) 번갈아 재고 중앙값을 쓴다.</li>
<li><b>잰 방법</b>: 프로세스 트리(부모 ID)의 개인 바이트·작업 집합·핸들·스레드·GDI/USER 개체를 합산. CPU는 <code>QueryProcessCycleTime</code>(사이클)을 이 PC의 사이클/ms({f(cpm / 1000 if cpm else None, 0)} k/ms, 같은 실행에서 보정)로 나눔 — 15.6 ms 단위인 일반 CPU 시간보다 정확하다. 시작 시간은 프로세스를 띄운 순간부터 마지막 메모의 내용이 준비된 순간까지(v1.1: 페이지가 본문을 그려 넣은 시점, v2: 창과 RichEdit 본문이 채워진 시점).</li>
<li><b>v2 타이핑</b>: 키 지연(4장)을 함께 재려고 키마다 동기로 보내고 본문을 바로 그리게 했다(<code>GM_TYPE_LATENCY</code>). 그래서 v2 타이핑 CPU(≈3.1 %)는 키를 대기열에 넣는 P6 측정(2.75–2.93 %, 기술 보고서 13.11절)보다 조금 높다.</li>
<li><b>입력 방식 차이</b>: v1.1은 페이지 안에서 <code>execCommand('insertText')</code>로, v2는 <code>WM_CHAR</code>로 글자를 넣었다. 둘 다 키보드 장치·IME를 거치지 않고 앱의 편집·저장 경로부터 잰다.</li>
</ul>

<h2 id="s3"><span class="no">3.</span>경우별 전체 결과</h2>
<table><caption>표 2. 경우별 측정값 — 중앙값 (최소–최대), {runs}회 <span class="M">측정</span></caption>
<thead><tr><th style="width:40%">지표</th><th class="num">v1.1</th><th class="num">v2</th></tr></thead>
<tbody>{''.join(full)}</tbody></table>

<h2 id="s4"><span class="no">4.</span>입력 지연</h2>
<table><caption>표 3. 키 하나의 처리 시간 (ms, p50 / p95, 회차별 값의 중앙값) <span class="M">측정</span></caption>
<thead><tr><th style="width:18%">경우</th><th class="num">v1.1 처리</th><th class="num">v1.1 다음 프레임까지</th><th class="num">v2 처리</th><th class="num">v2 처리 + 그리기</th></tr></thead>
<tbody>{''.join(lat_rows)}</tbody></table>
<p class="small">v1.1 "처리" = 글자를 넣는 호출(편집 + input 이벤트 → v1.1의 저장 호출) 시간, "다음 프레임까지" = 그 뒤 첫 애니메이션 프레임이 끝날 때까지(스타일·배치·그리기 포함, 다음 프레임을 기다리는 시간 포함). v2 "처리" = WM_CHAR → RichEdit → 변경 알림 → 메모 처리, "처리 + 그리기" = 이어서 본문을 바로 그린 시간까지. 두 경우 모두 화면 합성(DWM)이 다음 화면 주기에 보여 주는 시간은 같은 조건이라 빠져 있다. 정의가 완전히 같지 않으므로 순위보다 크기 정도로 읽는다.</p>

<h2 id="s5"><span class="no">5.</span>v1.1의 프로세스 구성</h2>
<table><caption>표 4. v1.1, 메모 1개 — 프로세스별 (1회차, 안정 후) <span class="M">측정</span></caption>
<thead><tr><th style="width:30%">프로세스</th><th class="num">개인 MB</th><th class="num">작업 집합 MB</th><th class="num">핸들</th><th class="num">스레드</th><th class="num">GDI</th><th class="num">USER</th></tr></thead>
<tbody>{pp}</tbody></table>
<p class="small">v1.1의 메모 창은 WebView2(Chromium)로 그린다: 앱 프로세스 1 + 브라우저·GPU(소프트웨어)·네트워크·저장소 유틸리티·크래시 수집·렌더러 6. 렌더러는 v1.1 설정(<code>--renderer-process-limit=1</code>)으로 하나를 공유한다. v2는 앱 프로세스 하나가 GDI와 RichEdit으로 직접 그린다.</p>

{disk}

<h2 id="s6"><span class="no">6.</span>실사용 상태 (참고)</h2>
<table><caption>표 6. 지금 켜져 있는 두 설치본을 읽기만 해서 잰 값 (120 s × 3, 중앙값) <span class="M">측정</span></caption>
<thead><tr><th>앱</th><th class="num">프로세스</th><th class="num">개인 MB</th><th class="num">작업 집합 MB</th><th class="num">핸들</th><th class="num">스레드</th><th class="num">GDI / USER</th><th class="num">유휴 CPU %</th></tr></thead>
<tbody>{''.join(live_rows)}</tbody></table>
<p class="small">두 앱의 상태가 다르다: 이때 v1.1은 열린 메모가 없어 WebView2가 떠 있지 않았고(트레이만 — 그래도 8.6 MB), v2는 메모 창이 열려 있었다. 같은 조건의 비교는 2–5장. 유휴 CPU는 이 측정에서만 일반 CPU 시간(15.6 ms 단위)으로 잼.</p>

<h2 id="s7"><span class="no">7.</span>반복성 (1차 측정과 비교)</h2>
<table><caption>표 7. 같은 시나리오를 먼저 한 번 더 잰 1차 결과 → 최종 (중앙값) <span class="M">측정</span></caption>
<thead><tr><th style="width:22%">경우</th><th style="width:8%">앱</th><th class="num">개인 MB</th><th class="num">시작 ms</th><th class="num">타이핑 CPU %</th></tr></thead>
<tbody>{''.join(cons)}</tbody></table>
<p class="small">1차 측정은 측정 장치를 고치기 전이다: v1.1 타이핑 신호를 0.25 s마다 IPC로 물어 유휴 CPU에 장치 몫이 섞였고(트레이만 0.23 %, 이벤트 대기로 바꾼 뒤 0.00 %), 트레이만 경우 v1.1을 손으로 실행해 목록 창이 열렸다(그래서 1차의 v1.1 트레이만 값은 목록 창 값). 메모리·시작 시간은 두 측정이 같은 범위다.</p>

<h2 id="s8"><span class="no">8.</span>한계</h2>
<ul>
<li>v1.1 숫자는 측정용 빌드의 값이다. 그리기·저장 코드는 그대로지만, 화면 밖 창을 보이는 창처럼 그리게 한 설정 때문에 <b>메모가 보이는 상태</b>의 값이다. 메모 창이 다른 창에 완전히 가려진 시간에는 Chromium이 그리기를 멈춰 유휴 CPU가 더 낮을 수 있다.</li>
<li>시작 시간의 끝점이 두 앱에서 같은 뜻은 아니다(v1.1 페이지 내용 준비 / v2 창·본문 준비). v2의 화면 밖 시험 창은 첫 WM_PAINT를 받지 않아 첫 그리기(≈1 ms)가 빠져 있고, v1.1의 첫 프레임은 내용 준비 뒤 수 ms 안이었다(표 2).</li>
<li>입력은 키보드 장치·한글 IME를 거치지 않았다. 사진은 저장된 메모를 다시 여는 경우만 쟀다(붙여넣기 정지는 기술 보고서 13.11절).</li>
<li>이 PC는 같은 빌드도 약 2.3배 느린 상태가 있다(13.2절). 번갈아 재서 두 앱이 같은 상태를 나눠 갖게 했다.</li>
</ul>
<p class="small">원자료: <code>gaeunmemo2/bench/results/compare_v11_v2.jsonl</code>(최종), <code>compare_v11_v2_round1.jsonl</code>(1차), <code>compare_live.json</code>(실사용), <code>compare_static.json</code>(크기). 측정 스크립트: <code>bench/compare/compare.py</code>, <code>live.ps1</code>, <code>report.py</code>. v1.1 측정용 패치: <code>bench/compare/v11bench/</code>.</p>
</body></html>
"""
    (DOCS / "perf.html").write_text(doc, encoding="utf-8")
    print("written", DOCS / "perf.html")


if __name__ == "__main__":
    main()
