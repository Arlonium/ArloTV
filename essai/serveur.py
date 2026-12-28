import http.server, os, re, socketserver, subprocess, sys
root, port = sys.argv[1], int(sys.argv[2])
B = f"http://127.0.0.1:{port}"
M3U = f"""#EXTM3U
#EXTINF:-1 group-title="Essai",Progressif 50
{B}/live/p50.ts
#EXTINF:-1 group-title="Essai",Entrelace 25
{B}/live/i25.ts
#EXTINF:-1 group-title="Essai",Entrelace H264
{B}/live/i25.ts
#EXTINF:-1 group-title="Essai",Coupee
{B}/live/absente.ts
#EXTINF:-1 group-title="Films",Le Phare (2025)
{B}/movie/film.mp4
#EXTINF:-1 group-title="Series",Le Port S01 E01
{B}/series/film.mp4
"""
class H(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    def log_message(self, f, *a): print(self.path, f % a, flush=True)
    def do_GET(self):
        name = os.path.basename(self.path)
        path = os.path.join(root, name)
        if name == "essai.m3u":
            d = M3U.encode(); self.send_response(200); self.send_header("Content-Length", str(len(d))); self.end_headers(); return self.wfile.write(d)
        if not os.path.isfile(path): return self.send_error(404)
        if self.path.startswith("/live/"):
            self.send_response(200); self.send_header("Content-Type", "video/mp2t"); self.send_header("Connection", "close"); self.end_headers(); self.close_connection = True
            p = subprocess.Popen(["ffmpeg", "-v", "error", "-re", "-stream_loop", "-1", "-i", path, "-c", "copy", "-map", "0", "-f", "mpegts", "-"], stdout=subprocess.PIPE)
            try:
                while (d := p.stdout.read1(65536)): self.wfile.write(d)
            except OSError: pass
            finally: p.kill(); p.wait()
            return
        size = os.path.getsize(path); m = re.match(r"bytes=(\d+)-(\d*)", self.headers.get("Range", ""))
        a = int(m[1]) if m else 0; b = int(m[2]) if m and m[2] else size - 1
        self.send_response(206 if m else 200); self.send_header("Accept-Ranges", "bytes"); self.send_header("Content-Length", str(b - a + 1))
        if m: self.send_header("Content-Range", f"bytes {a}-{b}/{size}")
        self.end_headers()
        with open(path, "rb") as f:
            f.seek(a); left = b - a + 1
            try:
                while left > 0 and (d := f.read(min(65536, left))): self.wfile.write(d); left -= len(d)
            except OSError: pass
class S(socketserver.ThreadingMixIn, http.server.HTTPServer): daemon_threads = True
S(("127.0.0.1", port), H).serve_forever()
