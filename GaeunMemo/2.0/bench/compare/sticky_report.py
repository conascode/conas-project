"""Writes the Windows Sticky Notes vs GaeunMemo 2 performance report (GM2-PERF-002) as HTML next
to the technical report; docs/build_pdf.py turns it into a PDF.

    python -I bench/compare/sticky_report.py
    python -I ../gaeunmemo/docs/build_pdf.py perf_sticky.html GaeunMemo2_vs_StickyNotes_Performance_Report.pdf

Sticky Notes: bench/results/sticky_notes.jsonl (sticky.py, measured 2026-11-23). GaeunMemo 2:
the v2 rows of bench/results/compare_v11_v2.jsonl (GM2-PERF-001, measured 2026-11-17) — not
measured again.
"""
import html
import json
import statistics
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent
RES = ROOT / "bench" / "results"
DOCS = ROOT.parent / "gaeunmemo" / "docs"
STICKY = RES / "sticky_notes.jsonl"
V2ROWS = RES / "compare_v11_v2.jsonl"
SNC, V2C = "#B7791F", "#534AB7"
STATIC = {"sticky_install_mb": 38.6, "sticky_frameworks": [("Microsoft.NET.Native.Framework.2.2", 12.8), ("Microsoft.VCLibs.140.00", 2.1), ("Microsoft.NET.Native.Runtime.2.2", 0.5)],
          "sticky_main_dll_mb": 35.57, "sticky_data_mb": 4.3, "v2_exe_b": 2299392, "v2_setup_b": 1097560}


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


def f(v, d=1):
    if v is None:
        return "—"
    if abs(v) >= 1000:
        return f"{v:,.0f}"
    return f"{v:.{d}f}"


def cellv(vals, d=1):
    m, (lo, hi) = med(vals), rng(vals)
    if m is None:
        return "—"
    n = len([v for v in vals if isinstance(v, (int, float))])
    if n > 1 and lo != hi:
        return f"<b>{f(m, d)}</b> <span class='rg'>({f(lo, d)}–{f(hi, d)})</span>"
    return f"<b>{f(m, d)}</b>"


def ratio(a, b):
    if a is None or b is None or b == 0:
        return "—"
    r = a / b
    return f"{r:,.0f}배" if r >= 10 else f"{r:.1f}배"


def bars(title, unit, pairs, d=1):
    """pairs: [(row name, Sticky Notes value, v2 value)] → paired horizontal bars."""
    w, lab, rowh = 640, 150, 30
    top = max([x for _, a, b in pairs for x in (a, b) if x is not None] + [1e-9])
    h = 22 + rowh * len(pairs) + 16
    out = [f'<svg viewBox="0 0 {w} {h}" width="100%" xmlns="http://www.w3.org/2000/svg" font-family="Malgun Gothic" font-size="10">',
           f'<text x="0" y="12" font-weight="700" font-size="11">{html.escape(title)}</text>',
           f'<rect x="{w - 210}" y="3" width="10" height="10" fill="{SNC}"/><text x="{w - 196}" y="12">스티커 메모</text>',
           f'<rect x="{w - 110}" y="3" width="10" height="10" fill="{V2C}"/><text x="{w - 96}" y="12">가은메모 2</text>']
    span = w - lab - 90
    for i, (name, a, b) in enumerate(pairs):
        y = 22 + i * rowh
        out.append(f'<text x="0" y="{y + 15}">{html.escape(name)}</text>')
        for j, (v, c) in enumerate(((a, SNC), (b, V2C))):
            if v is None:
                continue
            bw = max(1.5, span * v / top)
            yy = y + 2 + j * 12
            out.append(f'<rect x="{lab}" y="{yy}" width="{bw:.1f}" height="10" fill="{c}"/>')
            out.append(f'<text x="{lab + bw + 4:.1f}" y="{yy + 9}">{f(v, d)} {unit}</text>')
    out.append("</svg>")
    return "\n".join(out)


def main():
    sn = [r for r in load(STICKY) if not r.get("error")]
    v2all = [r for r in load(V2ROWS) if r["app"] == "v2"]
    v2 = {lab: [r for r in v2all if r["label"] == lab] for lab in ("0", "1", "10", "50", "1-pic")}
    runs = len(sn)
    g = lambda path: [get(r, path) for r in sn]
    gv = lambda lab, path: [get(r, path) for r in v2[lab]]
    S = {k: med(g(k)) for k in ("window_ms", "settled_ms", "process_ms", "settled.private_mb", "settled.ws_mb", "settled.processes", "settled.handles", "settled.threads",
                                "settled.gdi", "settled.user", "idle_cpu_pct", "typing_cpu_pct", "typed_chars", "after_typing.private_mb", "after_typing.ws_mb", "after_typing.handles")}
    V = {lab: {k: med(gv(lab, k)) for k in ("startup_ready_ms", "settled.private_mb", "settled.ws_mb", "settled.processes", "settled.handles", "settled.gdi", "settled.user",
                                              "idle_cpu_pct", "typing_cpu_pct", "typed_chars")} for lab in v2}
    host_delta = {}
    for exe in ("ApplicationFrameHost.exe", "RuntimeBroker.exe"):
        host_delta[exe] = med([(r.get("hosts_after_start", {}).get(exe, 0) - r.get("hosts_before", {}).get(exe, 0)) for r in sn])
    cpm = med(g("cycles_per_ms"))
    notes_ok = all(tuple(r.get("notes_before", ())) == tuple(r.get("notes_after", ())) for r in sn)
    when = sn[0]["time"][:10] if sn else "—"

    rows_main = [
        ("개인 메모리 (MB)", S["settled.private_mb"], V["1"]["settled.private_mb"], V["10"]["settled.private_mb"], 1),
        ("작업 집합 (MB)", S["settled.ws_mb"], V["1"]["settled.ws_mb"], V["10"]["settled.ws_mb"], 1),
        ("프로세스 수", S["settled.processes"], V["1"]["settled.processes"], V["10"]["settled.processes"], 0),
        ("핸들", S["settled.handles"], V["1"]["settled.handles"], V["10"]["settled.handles"], 0),
        ("GDI / USER 개체", None, None, None, 0),
        ("유휴 CPU (%, 60 s)", S["idle_cpu_pct"], V["1"]["idle_cpu_pct"], V["10"]["idle_cpu_pct"], 3),
        ("타이핑 CPU (%, 30 s, ≈16.7자/s)", S["typing_cpu_pct"], V["1"]["typing_cpu_pct"], V["10"]["typing_cpu_pct"], 2),
    ]
    main_tr = []
    for name, a, b, c, d in rows_main:
        if name.startswith("GDI"):
            main_tr.append(f"<tr><td>{name}</td><td class='num'>{f(S['settled.gdi'], 0)} / {f(S['settled.user'], 0)}</td><td class='num'>{f(V['1']['settled.gdi'], 0)} / {f(V['1']['settled.user'], 0)}</td>"
                           f"<td class='num'>{f(V['10']['settled.gdi'], 0)} / {f(V['10']['settled.user'], 0)}</td><td class='num'>—</td></tr>")
            continue
        main_tr.append(f"<tr><td>{name}</td><td class='num'><b>{f(a, d)}</b></td><td class='num'>{f(b, d)}</td><td class='num'>{f(c, d)}</td><td class='num'><b>{ratio(a, b)}</b></td></tr>")

    sn_full = [
        ("셸 실행 → 프로세스 생김 (ms)", "process_ms", 0), ("셸 실행 → 첫 창 보임 (ms)", "window_ms", 0), ("셸 실행 → CPU가 가라앉음 (ms)", "settled_ms", 0),
        ("개인 메모리 (MB)", "settled.private_mb", 1), ("작업 집합 (MB)", "settled.ws_mb", 1), ("프로세스 수", "settled.processes", 0),
        ("핸들", "settled.handles", 0), ("스레드", "settled.threads", 0), ("GDI 개체", "settled.gdi", 0), ("USER 개체", "settled.user", 0),
        ("유휴 CPU (%, 60 s)", "idle_cpu_pct", 3), ("타이핑 CPU (%, 30 s)", "typing_cpu_pct", 2), ("타이핑한 글자 수", "typed_chars", 0),
        ("타이핑 뒤 개인 메모리 (MB)", "after_typing.private_mb", 1), ("타이핑 뒤 작업 집합 (MB)", "after_typing.ws_mb", 1), ("타이핑 뒤 핸들", "after_typing.handles", 0),
    ]
    full_tr = "".join(f"<tr><td>{n}</td><td class='num'>{cellv(g(p), d)}</td></tr>" for n, p, d in sn_full)
    per_run = "".join(
        f"<tr><td>{i + 1}</td><td class='num'>{f(r.get('window_ms'), 0)}</td><td class='num'>{f(r.get('settled_ms'), 0)}</td><td class='num'>{f(get(r, 'settled.private_mb'))}</td>"
        f"<td class='num'>{f(r.get('idle_cpu_pct'), 3)}</td><td class='num'>{f(r.get('typing_cpu_pct'), 1)}</td><td class='num'>{f(r.get('typed_chars'), 0)}</td>"
        f"<td class='num'>{r.get('notes_before', ['?'])[1]} → {r.get('notes_after', ['?'])[1]}</td></tr>" for i, r in enumerate(sn))
    v2_tr = "".join(
        f"<tr><td>{name}</td><td class='num'>{f(V[lab]['startup_ready_ms'], 0) if V[lab]['startup_ready_ms'] else '—'}</td><td class='num'>{f(V[lab]['settled.private_mb'])}</td>"
        f"<td class='num'>{f(V[lab]['settled.processes'], 0)}</td><td class='num'>{f(V[lab]['idle_cpu_pct'], 3)}</td><td class='num'>{f(V[lab]['typing_cpu_pct'], 2) if V[lab]['typing_cpu_pct'] else '—'}</td></tr>"
        for lab, name in (("0", "트레이만"), ("1", "메모 1개"), ("10", "메모 10개"), ("50", "메모 50개"), ("1-pic", "사진 10장 메모 1개")))

    charts = [
        bars("개인 메모리 (MB, 중앙값; 스티커는 목록 창)", "MB", [("메모 창 1개", S["settled.private_mb"], V["1"]["settled.private_mb"]),
                                                ("가은 메모 10개", None, V["10"]["settled.private_mb"])]),
        bars("타이핑 중 CPU (%, 초당 ≈16.7자, 중앙값)", "%", [("새 메모에 입력", S["typing_cpu_pct"], V["1"]["typing_cpu_pct"])], 1),
        bars("시작: 실행 → 창 보임 (ms, 중앙값)", "ms", [("첫 창", S["window_ms"], V["1"]["startup_ready_ms"])], 0),
    ]

    sf = "".join(f"<li>{html.escape(n)} {mb} MB</li>" for n, mb in STATIC["sticky_frameworks"])
    doc = f"""<!doctype html>
<html lang="ko"><head><meta charset="utf-8">
<title>Windows 스티커 메모 대 가은메모 2 성능 비교 보고서</title>
<link rel="stylesheet" href="report.css">
<style>
@page {{ @top-left {{ content: "Windows 스티커 메모 대 가은메모 2 — 성능 비교 보고서"; }} @top-right {{ content: "GM2-PERF-002 · Rev 1.0 · {when}"; }} @bottom-left {{ content: "스티커 메모 {runs}회 측정 · 가은메모 2는 GM2-PERF-001 값"; }} }}
.rg {{ color: #666; font-size: 7.4pt; }}
.kpi {{ display: grid; grid-template-columns: repeat(4, 1fr); gap: 5pt; margin: 6pt 0; }}
.kpi div {{ border: 0.6pt solid #e0c58f; border-radius: 3pt; padding: 5pt 6pt; background: #FDF8EE; }}
.kpi b {{ display: block; font-size: 15pt; color: #4a3a1a; }}
.kpi span {{ font-size: 7.8pt; color: #444; }}
svg {{ margin: 3pt 0 8pt; }}
</style></head><body>
<section class="cover">
  <div class="band"></div>
  <h1>Windows 스티커 메모 대 가은메모 2<br>성능 비교 보고서</h1>
  <div class="sub">같은 PC · 같은 지표 · 같은 타이핑 시나리오 — 스티커 메모는 새로 측정, 가은메모 2는 GM2-PERF-001의 측정값</div>
  <table><tbody>
    <tr><th style="width:24%">문서 번호</th><td>GM2-PERF-002</td><th style="width:16%">개정</th><td>Rev 1.0 ({when})</td></tr>
    <tr><th>비교 대상</th><td colspan="3"><b>스티커 메모</b> Microsoft Sticky Notes 6.1.4.0 — UWP(XAML) + .NET Native, 설치본 그대로 · <b>가은메모 2</b> 2.0.0-p7 — Rust + Win32(GDI, RichEdit 5.0, SQLite)</td></tr>
    <tr><th>측정 환경</th><td colspan="3">AMD Ryzen AI 5 435 (논리 CPU 12개), RAM 16 GB, Windows 11 Home 10.0.26200, 2560×1600 @150 %, 단일 모니터</td></tr>
    <tr><th>관련 문서</th><td colspan="3">GM2-PERF-001 (v1.1 대 v2, 2026-11-17) · GM2-TDR-001 기술 보고서 Rev 3.5</td></tr>
  </tbody></table>
  <div class="abstract"><h3>요약</h3>
  <div class="kpi">
    <div><b>{ratio(S['settled.private_mb'], V['1']['settled.private_mb'])} 적음</b><span>개인 메모리<br>스티커 {f(S['settled.private_mb'])} MB → 가은 {f(V['1']['settled.private_mb'])} MB</span></div>
    <div><b>{ratio(S['typing_cpu_pct'], V['1']['typing_cpu_pct'])} 적음</b><span>타이핑 중 CPU<br>{f(S['typing_cpu_pct'])} % → {f(V['1']['typing_cpu_pct'], 2)} %</span></div>
    <div><b>{ratio(S['window_ms'], V['1']['startup_ready_ms'])} 빠름</b><span>실행 → 창<br>{f(S['window_ms'], 0)} ms → {f(V['1']['startup_ready_ms'], 0)} ms</span></div>
    <div><b>{f(S['idle_cpu_pct'], 3)} % / {f(V['1']['idle_cpu_pct'], 3)} %</b><span>유휴 CPU (60 s)<br>둘 다 사실상 0</span></div>
  </div>
  <p>Windows에 들어 있는 스티커 메모(6.1.4)를 이 PC에서 {runs}회 실행해, 가은메모 2를 잰 것과 같은 지표로 쟀다. 스티커 메모는 사용자의 메모 11개가 저장된 상태 그대로 목록 창이 뜨고, 타이핑은 새 메모 하나에 초당 ≈16.7자로 30초 넣었다(끝나면 그 메모는 지움). 가은메모 2는 다시 재지 않고 GM2-PERF-001의 값(메모 1개, 같은 문장·같은 속도)을 썼다. 결과: 스티커 메모는 <b>프로세스 1개</b>이지만 개인 메모리가 {f(S['settled.private_mb'])} MB로 가은메모 2 메모 1개({f(V['1']['settled.private_mb'])} MB)의 약 {ratio(S['settled.private_mb'], V['1']['settled.private_mb'])}이고, 타이핑 중 CPU는 {f(S['typing_cpu_pct'])} % 대 {f(V['1']['typing_cpu_pct'], 2)} %로 약 {ratio(S['typing_cpu_pct'], V['1']['typing_cpu_pct'])}다. 가만히 있을 때는 둘 다 CPU를 거의 쓰지 않는다. 스티커 메모 창은 Windows 공용 프로세스(ApplicationFrameHost, RuntimeBroker)의 도움을 받는데, 그 몫(시작 뒤 약 {f(sum(v for v in host_delta.values() if v))} MB 늘어남)은 위 숫자에 들어 있지 않다.</p>
  </div>
</section>

<h2 id="s1"><span class="no">1.</span>한눈에 보기</h2>
<table><caption>표 1. 핵심 비교 (중앙값) <span class="M">측정</span></caption>
<thead><tr><th style="width:34%">지표</th><th class="num">스티커 메모<br><span class="rg">목록 창, 메모 11개 저장</span></th><th class="num">가은메모 2<br><span class="rg">메모 1개 열림</span></th><th class="num">가은메모 2<br><span class="rg">메모 10개 열림</span></th><th class="num">차이<br><span class="rg">스티커 ÷ 가은(1개)</span></th></tr></thead>
<tbody>{''.join(main_tr)}
<tr><td>시작: 실행 → 창</td><td class='num'><b>{f(S['window_ms'], 0)} ms</b></td><td class='num'>{f(V['1']['startup_ready_ms'], 0)} ms</td><td class='num'>{f(V['10']['startup_ready_ms'], 0)} ms</td><td class='num'><b>{ratio(S['window_ms'], V['1']['startup_ready_ms'])}</b></td></tr>
</tbody></table>
<p class="small">시작 시간의 끝점이 다르다: 스티커 메모는 바깥에서 본 "첫 창이 보인 순간"(셸 실행 포함), 가은메모 2는 앱 안에서 잰 "메모 창과 본문이 채워진 순간". 스티커 메모는 셸이 UWP 앱을 활성화해 프로세스가 생기기까지만 {f(S['process_ms'], 0)} ms가 걸렸다 — 사용자가 시작 메뉴로 실행할 때도 거치는 단계다. 그래서 시작 시간 배수는 크기 정도로만 읽는다. 스티커 메모가 창을 띄운 뒤 일을 마치고 CPU가 가라앉기까지는 {f(S['settled_ms'], 0)} ms였다.</p>
{charts[0]}
{charts[1]}
{charts[2]}

<h2 id="s2" style="break-before:page"><span class="no">2.</span>측정 방법</h2>
<ul>
<li><b>스티커 메모</b>: 설치본(Microsoft.MicrosoftStickyNotes 6.1.4.0)을 그대로 썼다. 사용자의 메모 11개(열린 메모 0개)가 저장된 상태라 실행하면 목록 창이 뜬다. 메모를 따로 만들어 넣지 않았다 — 저장소가 계정 동기화와 묶여 있어 시험 데이터를 넣을 수 없다. 메모 내용은 읽지 않았고, 개수만 실행 전후로 셌다.</li>
<li><b>순서</b>: 셸로 실행(<code>shell:AppsFolder\\…!App</code>) → 프로세스·첫 창 시각 → CPU가 가라앉을 때까지(250 ms 구간 두 번 연속 한 코어의 2 % 미만) → 창이 뜬 지 8 s 뒤 메모리·개체 → 유휴 60 s → Ctrl+N으로 새 메모 → 30 s 타이핑 → 타이핑 뒤 메모리 → 측정용 메모 삭제(Ctrl+D, 삭제) → 종료. 회차 사이 10 s.</li>
<li><b>타이핑</b>: 가은메모 2와 같은 문장("가나다라 abc 한글 입력 ")을 60 ms마다 한 글자(초당 ≈16.7자), 24번째마다 줄바꿈. 스티커 메모는 다른 프로세스라 <code>SendInput</code>(유니코드 글자 키, IME를 거치지 않음)으로 넣었고, 키마다 먼저 스티커 메모가 앞에 있는지 확인했다(아니면 멈춤 — 멈춘 회차 없음).</li>
<li><b>잰 방법</b>: GM2-PERF-001과 같은 코드(<code>compare.py</code>)로 프로세스 트리의 개인 바이트·작업 집합·핸들·스레드·GDI/USER 개체를 합산하고, CPU는 <code>QueryProcessCycleTime</code>(사이클)을 이 PC의 사이클/ms({f(cpm / 1000 if cpm else None, 0)} k/ms, 같은 실행에서 보정)로 나눴다.</li>
<li><b>가은메모 2</b>: 다시 재지 않았다. GM2-PERF-001(2026-11-17, 2.0.0-p7, 3회 중앙값)의 v2 값이다. 그 뒤 고친 것(p7.1 목록 그리기, p7.2 한글 조합 중 저장)은 이 지표들에 영향이 없는 경로다.</li>
</ul>

<h2 id="s3"><span class="no">3.</span>스티커 메모 전체 결과</h2>
<table><caption>표 2. 스티커 메모 — 중앙값 (최소–최대), {runs}회 <span class="M">측정</span></caption>
<thead><tr><th style="width:55%">지표</th><th class="num">스티커 메모</th></tr></thead>
<tbody>{full_tr}</tbody></table>
<table><caption>표 3. 회차별 값 <span class="M">측정</span></caption>
<thead><tr><th>회차</th><th class="num">창 보임 ms</th><th class="num">가라앉음 ms</th><th class="num">개인 MB</th><th class="num">유휴 CPU %</th><th class="num">타이핑 CPU %</th><th class="num">글자</th><th class="num">메모 수 (전 → 후)</th></tr></thead>
<tbody>{per_run}</tbody></table>
<p class="small">본 측정 전에 짧은 시험 실행과 정리 작업으로 앱을 몇 번 띄웠으므로 세 회차 모두 디스크 캐시가 데워진 상태다(가은메모 2도 데운 뒤 측정). 메모 수는 매 회차 같은 값으로 돌아왔다({'모두 같음' if notes_ok else '다른 회차 있음 — 표 확인'}).</p>

<h2 id="s4"><span class="no">4.</span>Windows 공용 프로세스 몫</h2>
<table><caption>표 4. 스티커 메모 실행 전 → 창이 뜬 뒤, 공용 프로세스의 개인 메모리 증가 (MB, 중앙값) <span class="M">측정</span></caption>
<thead><tr><th style="width:50%">프로세스</th><th class="num">증가</th></tr></thead>
<tbody>{''.join(f"<tr><td>{html.escape(k)}</td><td class='num'>{f(v)}</td></tr>" for k, v in host_delta.items())}</tbody></table>
<p class="small">UWP 앱의 창 틀은 ApplicationFrameHost가 그리고, 권한 확인은 RuntimeBroker가 맡는다. 둘 다 다른 앱과 함께 쓰는 프로세스라 표 1에 넣지 않았다. 증가분에는 그 시간에 다른 앱이 쓴 몫이 섞일 수 있어 참고값이다. 가은메모 2는 일반 Win32 창이라 이런 몫이 없다.</p>

<h2 id="s5"><span class="no">5.</span>가은메모 2 기준값 (GM2-PERF-001)</h2>
<table><caption>표 5. 가은메모 2 — 중앙값, 3회 (2026-11-17) <span class="M">측정</span></caption>
<thead><tr><th style="width:28%">경우</th><th class="num">시작 ms</th><th class="num">개인 MB</th><th class="num">프로세스</th><th class="num">유휴 CPU %</th><th class="num">타이핑 CPU %</th></tr></thead>
<tbody>{v2_tr}</tbody></table>

<h2 id="s6"><span class="no">6.</span>설치 크기</h2>
<table><caption>표 6. 설치·배포 크기 <span class="M">측정</span></caption>
<thead><tr><th style="width:36%">항목</th><th class="num">스티커 메모</th><th class="num">가은메모 2</th></tr></thead><tbody>
<tr><td>앱 설치 폴더</td><td class="num">{STATIC['sticky_install_mb']} MB (본체 DLL {STATIC['sticky_main_dll_mb']} MB)</td><td class="num">{STATIC['v2_exe_b'] / 1048576:.1f} MB (exe 1개)</td></tr>
<tr><td>함께 필요한 런타임</td><td><ul style="margin:0">{sf}</ul></td><td>없음</td></tr>
<tr><td>설치 파일</td><td>Microsoft Store / Windows 기본 포함</td><td class="num">{STATIC['v2_setup_b']:,} B</td></tr>
<tr><td>앱 데이터 폴더 (지금)</td><td class="num">{STATIC['sticky_data_mb']} MB (메모 11개)</td><td>—</td></tr>
</tbody></table>

<h2 id="s7"><span class="no">7.</span>한계</h2>
<ul>
<li><b>조건이 완전히 같지 않다.</b> 스티커 메모는 사용자의 메모 11개가 든 실제 저장소와 목록 창 상태로, 가은메모 2는 시험 메모 1개(≈1 KB 서식 본문)가 열린 상태로 쟀다. 스티커 메모 타이핑 중에는 목록 창과 새 메모 창 두 개가 떠 있었다.</li>
<li><b>측정 날짜가 다르다.</b> 이 PC는 같은 빌드도 빠른 상태와 약 2.3배 느린 상태가 섞여 나온다(기술 보고서 13.2절). 두 앱을 번갈아 재지 않았으므로 시작 시간·CPU 비교에는 이 오차가 들어 있다. 메모리·프로세스 수는 이 영향을 받지 않는다.</li>
<li><b>입력 경로가 다르다.</b> 가은메모 2는 <code>WM_CHAR</code>를 창에 직접, 스티커 메모는 <code>SendInput</code>으로 키보드 입력 경로를 거쳤다. 시스템의 입력 처리 몫은 앱 프로세스 CPU에 들어가지 않지만, 앱이 키 이벤트를 받는 단계가 조금 더 길다.</li>
<li><b>창 상태가 다르다.</b> 스티커 메모는 실제 화면에 떠 있고 앞에 있었다. 가은메모 2 시험 창은 화면 밖이었다. 스티커 메모의 계정 동기화는 측정 중에도 켜져 있었다(측정용 메모가 동기화될 수 있었음).</li>
<li>시작 시간은 끝점의 뜻이 다르다(1장 표 아래 설명).</li>
</ul>
<p class="small">원자료: <code>gaeunmemo2/bench/results/sticky_notes.jsonl</code>(스티커 메모), <code>compare_v11_v2.jsonl</code>(가은메모 2). 측정 스크립트: <code>bench/compare/sticky.py</code>, 보고서: <code>bench/compare/sticky_report.py</code>.</p>
</body></html>
"""
    (DOCS / "perf_sticky.html").write_text(doc, encoding="utf-8")
    print("written", DOCS / "perf_sticky.html")


if __name__ == "__main__":
    main()
