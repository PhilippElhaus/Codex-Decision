"""Capture the real Decision webviews with synthetic, key-free example state."""

from pathlib import Path
from html import unescape
import argparse
import json
import re
import subprocess
import tempfile
from urllib.parse import quote

from PIL import Image

from windows_browser import browser_environment, remove_profile, windows_path

ROOT = Path(__file__).resolve().parents[1]
IMAGES = ROOT.parent / 'docs' / 'images'


COMPOSER_CAPTURES = (
    ('composer', 'decision-toggle.png', 620, 240),
    ('tooltip', 'decision-activity.png', 900, 560),
    ('onboarding', 'decision-connect.png', 950, 610),
    ('settings', 'decision-settings-overview.png', 1040, 1280),
)


def crop_activity(path: Path, layout: dict) -> None:
    """Keep the actual tooltip and composer, excluding empty canvas above."""
    with Image.open(path) as captured:
        top = max(0, int((layout['activityTop'] - 12) * 2))
        if not top < captured.height:
            raise RuntimeError('Composer activity exceeds the capture')
        captured.crop((0, top, captured.width, captured.height)).save(path, optimize=True)


def crop_settings(path: Path, layout: dict) -> None:
    """Crop the published overview at the next section boundary."""
    with Image.open(path) as settings:
        split = layout['settingsSplit'] * 2
        bottom = layout['settingsBottom'] * 2
        if not 0 < split < bottom <= settings.height:
            raise RuntimeError(f'Settings sections exceed the capture: {layout}')
        overview = settings.crop((0, 0, settings.width, split))
    overview.save(path, optimize=True)



def chromium_capture() -> None:
    from playwright.sync_api import sync_playwright

    IMAGES.mkdir(parents=True, exist_ok=True)
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(headless=True)
        try:
            for state, name, width, height in COMPOSER_CAPTURES:
                page = browser.new_page(viewport={'width': width, 'height': height}, device_scale_factor=2)
                page.goto((ROOT.parent / 'tests/browser/visual_harness.html').as_uri() + '?demo=' + state)
                page.wait_for_function('document.title === "DECISION_VISUAL_READY"')
                if state == 'composer':
                    assert page.locator('#codex-decision-menu').count() == 0
                    assert page.locator('#codex-decision-button').get_attribute('role') == 'switch'
                    assert page.locator('#codex-decision-button').get_attribute('aria-checked') == 'true'
                    layout = json.loads(page.locator('body').get_attribute('data-layout'))
                    assert abs(layout['buttonTop'] - layout['anchorTop'] - layout['screenshotOffset']) <= 10
                elif state == 'tooltip':
                    assert page.locator('#codex-decision-tip').is_visible()
                    assert page.locator('#codex-decision-requests').inner_text() == '2 API requests · 14 skipped outputs'
                    assert 'too short to check' in page.locator('#codex-decision-hook-activity').inner_text()
                elif state == 'onboarding':
                    assert page.locator('#codex-decision-connect').is_visible()
                    assert page.locator('#codex-decision-key').input_value() == ''
                else:
                    assert page.locator('#codex-decision-settings-panel').is_visible()
                    assert page.locator('#codex-decision-settings-lifetime-tokens').inner_text() == '87,320'
                    assert page.locator('#codex-decision-settings-thresholds h2').count() == 1
                    assert page.locator('#codex-decision-settings-output-relevant_max').input_value() == '5%'
                    assert page.locator('#codex-decision-settings-relevance-guard').count() == 0
                page.screenshot(path=str(IMAGES / name))
                if state == 'tooltip':
                    crop_activity(IMAGES / name, json.loads(page.locator('body').get_attribute('data-layout')))
                if state == 'settings':
                    crop_settings(IMAGES / name, json.loads(page.locator('body').get_attribute('data-layout')))
                print(name)
                page.close()
            page = browser.new_page(viewport={'width': 1100, 'height': 1250}, device_scale_factor=2)
            page.goto((ROOT.parent / 'tests/browser/visual_harness.html').as_uri() + '?demo=onboarding&custom')
            page.wait_for_function('document.title === "DECISION_VISUAL_READY"')
            assert page.locator('#codex-decision-provider').input_value() == 'custom'
            assert page.locator('#codex-decision-auth').input_value() == 'basic'
            for field in ('password', 'response-model', 'ca-certificate'):
                control = page.locator(f'#codex-decision-{field}')
                assert control.is_visible() and control.input_value() == ''
            assert page.locator('#codex-decision-endpoint').input_value() == 'https://decisions.example.com/v1/decisions'
            page.screenshot(path=str(IMAGES / 'decision-connect-custom.png'))
            print('decision-connect-custom.png')
            page.close()
            for state, name, height, count, expected in (
                ('fifty', 'decision-panel.png', 900, 50, ('47 / 50 removed',)),
                ('fifty&totals', 'decision-totals.png', 900, 0, ('This thread', 'Why outputs were skipped', 'Observed outputs')),
            ):
                page = browser.new_page(viewport={'width': 1200, 'height': height})
                page.goto((ROOT.parent / 'tests/browser/decision_panel_harness.html').as_uri() + f'?{state}&capture')
                page.wait_for_function('document.title === "DECISION_LINE_PANEL_READY"')
                assert page.locator('.card-kicker,.batch-summary,.batch-legend').count() == 0
                assert page.locator('.batch-row').count() == count
                assert all(text in page.locator('body').inner_text() for text in expected)
                capture_height = int(page.locator('body').get_attribute('data-capture-height'))
                assert 0 < capture_height <= height
                page.screenshot(path=str(IMAGES / name), clip={
                    'x': 0, 'y': 0, 'width': 1200, 'height': capture_height,
                })
                print(name)
                page.close()
            page = browser.new_page(viewport={'width': 1200, 'height': 850})
            page.goto((ROOT.parent / 'tests/browser/decision_panel_raw_harness.html').as_uri())
            page.wait_for_function('document.title === "DECISION_RAW_READY"')
            assert all(json.loads(page.locator('body').get_attribute('data-result')).values())
            assert page.locator('#raw-skips-toggle').is_checked()
            assert page.locator('.raw-skip-entry').count() == 2
            page.screenshot(path=str(IMAGES / 'decision-skipped-raw.png'))
            print('decision-skipped-raw.png')
            page.close()
        finally:
            browser.close()


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--browser', choices=['edge', 'chromium'], default='edge')
    if parser.parse_args().browser == 'chromium':
        chromium_capture()
        return
    edge, temporary = browser_environment()
    IMAGES.mkdir(parents=True, exist_ok=True)
    profile = Path(tempfile.mkdtemp(prefix='jev-docs-', dir=temporary))
    try:
        target = windows_path(ROOT.parent / 'tests/browser/visual_harness.html').replace('\\', '/')
        address = 'file:///' + quote(target, safe='/:')
        for state, name, width, height in COMPOSER_CAPTURES:
            output = IMAGES / name
            result = subprocess.run([
                str(edge), '--headless', '--disable-gpu', '--no-first-run',
                '--no-default-browser-check', '--disable-extensions',
                '--hide-scrollbars', '--force-device-scale-factor=2',
                '--virtual-time-budget=950', f'--window-size={width},{height}',
                f'--user-data-dir={windows_path(profile / state)}',
                '--dump-dom', f'--screenshot={windows_path(output)}', address + '?demo=' + state,
            ], capture_output=True, text=True, timeout=30, check=False)
            if result.returncode != 0 or not output.is_file() or output.stat().st_size < 1000:
                raise RuntimeError(f'Could not capture {name}: exit={result.returncode}')
            output.chmod(0o644)
            found = re.search(r'data-layout="([^"]+)"', result.stdout)
            if not found:
                raise RuntimeError(f'Could not inspect {name} layout')
            layout = json.loads(unescape(found.group(1)))
            if state not in ('onboarding', 'settings') and abs((layout['buttonTop'] - layout['anchorTop']) - layout['screenshotOffset']) > 10:
                raise RuntimeError(f'{name} is vertically misaligned: {layout}')
            if state == 'tooltip' and ('2 API requests · 14 skipped outputs' not in result.stdout or
                                       'Output too short to check.' not in result.stdout):
                raise RuntimeError('Composer activity counts and latest hook outcome were not rendered')
            if state == 'tooltip':
                crop_activity(output, layout)
            if state == 'onboarding' and 'id="codex-decision-connect"' not in result.stdout:
                raise RuntimeError('Connect Decision overlay was not rendered')
            if state == 'settings' and ('id="codex-decision-settings-panel"' not in result.stdout or
                                        'id="codex-decision-settings-lifetime-tokens"' not in result.stdout or
                                        '87,320' not in result.stdout or
                                        'All sessions' not in result.stdout or
                                        'Omit cutoff' not in result.stdout or
                                        '>Filter</option>' not in result.stdout):
                raise RuntimeError('Decision settings were not rendered in Codex settings')
            if state == 'settings':
                crop_settings(output, layout)
            print(f'{name}: {output.stat().st_size} bytes; layout={layout}')
        panel_address = 'file:///' + quote(windows_path(ROOT.parent / 'tests/browser/decision_panel_harness.html').replace('\\', '/'), safe='/:')
        for state, name, height, row_count, expected in (
            ('fifty', 'decision-panel.png', 900, 50, ('47 / 50 removed',)),
                ('fifty&totals', 'decision-totals.png', 900, 0, ('This thread', 'Why outputs were skipped', 'Observed outputs')),
        ):
            panel = IMAGES / name
            result = subprocess.run([
                str(edge), '--headless', '--disable-gpu', '--no-first-run',
                '--no-default-browser-check', '--disable-extensions', '--hide-scrollbars',
                '--force-device-scale-factor=1', '--virtual-time-budget=1500',
                f'--window-size=1200,{height}', f'--user-data-dir={windows_path(profile / state)}',
                '--dump-dom', f'--screenshot={windows_path(panel)}', panel_address + f'?{state}&capture',
            ], capture_output=True, text=True, timeout=30, check=False)
            if (result.returncode != 0 or not panel.is_file() or 'DECISION_LINE_PANEL_READY' not in result.stdout or
                    result.stdout.count('class="batch-row ') != row_count or
                    any(text not in result.stdout for text in expected)):
                raise RuntimeError(f'Could not capture the current Decision panel: {name}')
            bounds = re.search(r'data-capture-height="(\d+)"', result.stdout)
            if not bounds:
                raise RuntimeError(f'Could not inspect {name} content height')
            capture_height = int(bounds.group(1))
            with Image.open(panel) as captured:
                if not 0 < capture_height <= captured.height:
                    raise RuntimeError(f'{name} content exceeds the capture height')
                captured.crop((0, 0, captured.width, capture_height)).save(panel, optimize=True)
            panel.chmod(0o644)
            print(f'{panel.name}: {panel.stat().st_size} bytes')
    finally:
        remove_profile(profile, 'jev-docs-')


if __name__ == '__main__':
    main()
