#!/usr/bin/env python3
"""
Zero-dependency macOS companion script for ra6m3-deskhub.
Pushes live Mac CPU%, RAM%, and uptime to the HMI-Board over UDP port 9000.

Usage:
    python3 scripts/mac_stats_pusher.py <BOARD_IP>
"""
import socket
import subprocess
import sys
import time


def read_mac_stats():
    cpu_pct = 0
    ram_pct = 0
    try:
        out = subprocess.check_output(["top", "-l", "1", "-n", "0"], text=True, timeout=3)
        for line in out.splitlines():
            if "CPU usage:" in line:
                # e.g. CPU usage: 12.34% user, 5.67% sys, 81.99% idle
                parts = line.split("idle")[0].split(",")
                idle = float(parts[-1].strip().rstrip("%"))
                cpu_pct = max(0, min(100, int(round(100.0 - idle))))
            elif "PhysMem:" in line:
                # e.g. PhysMem: 14G used (2345M wired, ...), 2048M unused.
                used_part = line.split("PhysMem:")[1].split("used")[0].strip()
                unused_part = line.split("),")[1].split("unused")[0].strip()

                def to_mb(s):
                    s = s.strip()
                    if s.endswith("G"):
                        return float(s[:-1]) * 1024.0
                    if s.endswith("M"):
                        return float(s[:-1])
                    if s.endswith("K"):
                        return float(s[:-1]) / 1024.0
                    return float(s)

                used = to_mb(used_part)
                unused = to_mb(unused_part)
                if used + unused > 0:
                    ram_pct = max(0, min(100, int(round(100.0 * used / (used + unused)))))
    except Exception:
        pass
    return cpu_pct, ram_pct


def main():
    if len(sys.argv) < 2:
        print("Usage: python3 scripts/mac_stats_pusher.py <BOARD_IP>")
        sys.exit(1)

    target_ip = sys.argv[1]
    sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    print(f"Pushing Mac stats to {target_ip}:9000 every 2s (Ctrl+C to stop)...")
    while True:
        cpu, ram = read_mac_stats()
        payload = f"cpu={cpu},ram={ram}".encode("ascii")
        sock.sendto(payload, (target_ip, 9000))
        print(f"  sent: {payload.decode()}")
        time.sleep(2)


if __name__ == "__main__":
    main()
