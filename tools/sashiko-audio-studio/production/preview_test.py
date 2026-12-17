"""Optional browser smoke test of a rendered studio, using Python Playwright."""
import argparse
from pathlib import Path

from playwright.sync_api import sync_playwright


def verify(page, out):
    errors = []
    page.on("pageerror", lambda error: errors.append(str(error)))
    page.goto((out / "index.html").as_uri())
    page.wait_for_selector(".track")
    assert page.locator("#feedback").inner_text() == ""
    page.screenshot(path=out.parent / "studio.png", full_page=True)
    page.click("#play")
    page.wait_for_function("player.position() > .4 && player.bands.some(n=>n>10)")
    page.click(".track:first-child button:last-child")
    page.wait_for_function("player.playing && player.sources.length === player.tracks.length")
    page.wait_for_function("player.sources[0].gain.gain.value > .99 && player.sources[1].gain.gain.value < .01")
    page.click("#presets button:last-child")
    page.wait_for_function("Math.abs(player.sources[0].gain.gain.value-.2)<.01 && player.sources.at(-1).gain.gain.value<.01")
    page.click("#reset")
    page.wait_for_function("player.sources.every(s=>s.gain.gain.value > .99)")
    page.fill("#from", "3")
    page.fill("#to", "3")
    page.press("#to", "Tab")
    page.wait_for_function("player.repeat && player.position() >= player.lo && player.hi <= player.bar*3+.01")
    page.wait_for_timeout(2800)
    assert page.evaluate("player.playing && player.position() < player.hi && player.position() >= player.lo")
    page.click("#play")
    page.fill("#memo", "試聴メモ")
    page.click("#comment button")
    assert page.locator("#notes li").count() == 1
    page.reload()
    page.wait_for_selector("#notes li")
    page.click("#notes li button:last-child")
    page.click("#playlist button:nth-child(2)")
    page.set_input_files("#ref", out / "guardian.flac")
    page.wait_for_function("player.useB && Math.abs(player.bGain - 1)<.002")
    page.click("#play")
    page.wait_for_function("player.playing && player.sources.length===2")
    page.click("#a")
    page.wait_for_function("player.sources[1].gain.gain.value < .01")
    page.click("#playlist button:nth-child(3)")
    page.click("#play")
    page.wait_for_function("player.position() > .15")
    page.click("#playlist button:last-child")
    page.click("#play")
    page.wait_for_function("player.position() > .15")
    page.click("#tracks button[title=stone1]")
    page.wait_for_function("player.position() > .1 && player.song.id === 'stone1'")
    page.screenshot(path=out.parent / "effects.png", full_page=True)
    page.set_viewport_size({"width": 390, "height": 844})
    page.click("#playlist button:first-child")
    assert page.evaluate("document.documentElement.scrollWidth <= window.innerWidth")
    page.screenshot(path=out.parent / "narrow.png", full_page=True)
    assert page.locator("#feedback").inner_text() == ""
    assert not errors, errors


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("work", type=Path)
    cli.add_argument("--chromium")
    opts = cli.parse_args()
    with sync_playwright() as p:
        browser = p.chromium.launch(executable_path=opts.chromium, headless=True)
        verify(browser.new_page(viewport={"width": 1400, "height": 960}), opts.work.resolve() / "audio")
        browser.close()
        print("Offline listening room passed")
