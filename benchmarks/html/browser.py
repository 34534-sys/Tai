"""Optional Chromium test with Playwright. Run from the extracted package."""
from pathlib import Path
import select
import subprocess as sp
import sys
import tempfile

from playwright.sync_api import sync_playwright

tai = Path(sys.argv[1]).resolve()
root = Path(__file__).resolve().parents[2]

def verify(browser, cmd):
    proc = sp.Popen(cmd, stderr=sp.PIPE, text=True)
    page = browser.new_page(viewport={"width":1080,"height":780})
    try:
        assert select.select([proc.stderr],[],[],10)[0]
        line = proc.stderr.readline()
        assert line.startswith("Tai listening "), line
        page.set_default_timeout(8000)
        resp = page.goto(line.strip().split()[-1])
        assert resp.status == 200 and page.title() == "Tai Data Studio"
        metrics = page.locator("strong")
        assert metrics.all_text_contents() == ["24","24","36","19","29","12"]
        assert metrics.first.evaluate("(e)=>getComputedStyle(e).fontSize") == "32px"
        page.set_viewport_size({"width":375,"height":812})
        page.locator("input").fill("3, 1, 2")
        page.locator("button").click()
        page.wait_for_load_state("load")
        assert list(map(float,metrics.all_text_contents())) == [2,2,3,1.5,2.5,1]
        assert page.evaluate("document.documentElement.scrollWidth") <= 375
        bad = 'ไทย & " <b>ตัวอย่าง</b>'
        page.locator("input").fill(bad)
        page.locator("button").click()
        page.get_by_role("alert").wait_for()
        assert page.locator("input").input_value() == bad
    finally:
        page.close()
        if proc.poll() is None:
            proc.terminate()
        proc.wait(timeout=5)

with tempfile.TemporaryDirectory() as tmp, sync_playwright() as pw:
    src = Path(tmp)/"dashboard.tai"
    app = Path(tmp)/"dashboard"
    src.write_text((root/"examples/dashboard.tai").read_text().replace("serve(8082,", "serve(0,"))
    sp.run([tai,"build",src,"--native", "--release","-o",app],check=True)
    browser = pw.chromium.launch()
    verify(browser, [tai,"run",src])
    verify(browser, [app])
    print("Chromium",browser.version,"verified dashboard in both modes")
    browser.close()
