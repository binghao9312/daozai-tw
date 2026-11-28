import argparse
import math
import re
import statistics
from pathlib import Path


FRAME = re.compile(
    r"^間隔 (\d+) ms｜頁面 (\d+)｜展開 (true|false)｜.*"
    r"｜過渡 (true|false) 互動起點 (true|false) 相容 (true|false)$"
)


def read_frames(path):
    for line in path.read_text(encoding="utf-8-sig").splitlines():
        match = FRAME.fullmatch(line)
        if match:
            interval, page, expanded, transition, interactive, compatible = match.groups()
            yield int(interval), page, expanded, transition, interactive, compatible


def check(animation, idle):
    active_frames = list(read_frames(animation))
    intervals = []
    entry_intervals = []
    for previous, current in zip(active_frames, active_frames[1:]):
        if previous[1:4] == current[1:4] and current[2:4] == ("true", "true"):
            if current[4:] != ("true", "true"):
                raise ValueError("動畫未按相容互動幀交付")
            if previous[4:] == ("true", "true"):
                intervals.append(current[0])
            else:
                entry_intervals.append(current[0])
    if len(intervals) < 45:
        raise ValueError(f"連續動畫幀樣本不足 45 個，實際 {len(intervals)} 個")
    median = statistics.median(intervals)
    p95 = sorted(intervals)[math.ceil(len(intervals) * 0.95) - 1]
    print(f"互動幀間隔 {len(intervals)} 個，平均 {statistics.mean(intervals):.1f} ms，P50 {median:g} ms，P95 {p95} ms")
    if entry_intervals:
        mixed = sorted(intervals + entry_intervals)
        mixed_p95 = mixed[math.ceil(len(mixed) * 0.95) - 1]
        startup = "、".join(map(str, entry_intervals))
        print(f"含啟動的 {len(mixed)} 個更新間隔，平均 {statistics.mean(mixed):.1f} ms，P95 {mixed_p95} ms")
        print(f"各次啟動的更新入口差值 {startup} ms")

    idle_animation = sum(
        transition == "true" or (interactive == "true" and interval <= 34)
        for interval, _, _, transition, interactive, _ in read_frames(idle)
    )
    print(f"靜止取樣有 {idle_animation} 個動畫或高頻互動讀回幀")
    if not 12 <= median <= 21 or p95 > 25 or idle_animation:
        raise ValueError("幀間隔或靜止讀回不符合驗收要求")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description="檢查相容渲染的畫布動畫和靜止幀記錄")
    parser.add_argument("animation", type=Path, help="數字翻動頁的動畫幀日誌")
    parser.add_argument("idle", type=Path, help="靜止畫布穩定後另採集的 30 秒日誌")
    args = parser.parse_args()
    try:
        check(args.animation, args.idle)
    except ValueError as error:
        parser.exit(1, f"{error}\n")
