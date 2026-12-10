"""Run the real composer and panel scripts against a synthetic VS Code bridge."""

import argparse
from html import unescape
import json
from pathlib import Path
import re
import subprocess
import tempfile
from urllib.parse import quote

from windows_browser import browser_environment, remove_profile, windows_path

HARNESSES = Path(__file__).resolve().parents[2] / 'tests/browser'
PANEL_FIELDS = (
    'newBatchShown', 'minimalHeader', 'outputStatusClear', 'sameDecisionDidNotRestart',
    'positionsStable', 'parallelGrowth', 'fadeAfterGrowth', 'noNestedScroll',
    'tenCharacterBars', 'fixedTrackWidths', 'compactRows', 'singleLineRows', 'keepReasonAvailable',
    'activityUpdates', 'activityPreservesRows', 'stickyActivity',
)


def smoke(read_report):
    reports = []
    for width, motion in ((360, 'reduce'), (720, 'no-preference'), (1200, 'reduce'), (2800, 'no-preference')):
        outcome = read_report('browser_harness.html', width=width, motion=motion)
        if not outcome.get('ok'):
            raise AssertionError({'viewport': width, **outcome})
        reports.append({'requested_width': width, 'motion': motion, **outcome})

    for width in (360, 1200):
        for sample in ('fifty', 'legacy'):
            report = read_report('decision_panel_harness.html', width=width, query='?' + sample,
                                 title='DECISION_LINE_PANEL_READY', attribute='data-report')
            assert all(report[field] for field in PANEL_FIELDS), {'viewport': width, 'sample': sample, **report}
            assert not report['horizontalOverflow'], report
            reports.append({'panel': sample, 'requested_width': width, **report})

    empty = read_report('decision_panel_empty_harness.html', title='DECISION_EMPTY_READY')
    assert empty['activity'], empty
    for panel, label, states in (('totals', 'totals_panel', ('', '?restored')),
                                 ('protected', 'protected_panel', ('',)),
                                 ('triage', 'triage_panel', ('',))):
        for width in (360, 1200):
            for state in states:
                report = read_report(f'decision_panel_{panel}_harness.html', width=width, query=state,
                                     title=f'DECISION_{panel.upper()}_READY')
                assert all(report.values()), report
                metadata = {'state': state} if panel == 'totals' else {}
                reports.append({label: True, 'requested_width': width, **metadata, **report})
    return reports


def chromium_smoke():
    from playwright.sync_api import sync_playwright

    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(headless=True)
        try:
            def read_report(filename, *, width=None, motion=None, query='', title=None, attribute='data-result'):
                options = {'viewport': {'width': width, 'height': 600}} if width else {}
                if motion:
                    options['reduced_motion'] = motion
                page = browser.new_page(**options)
                try:
                    page.goto((HARNESSES / filename).as_uri() + query)
                    if title:
                        page.wait_for_function('title => document.title === title', arg=title)
                        return json.loads(page.locator('body').get_attribute(attribute))
                    page.wait_for_function('document.getElementById("results").textContent.startsWith("{")', timeout=45000)
                    return json.loads(page.locator('#results').inner_text())
                finally:
                    page.close()

            return smoke(read_report)
        finally:
            browser.close()


def edge_smoke():
    edge, temporary = browser_environment()
    prefix = 'decision-edge-test-'
    profile = Path(tempfile.mkdtemp(prefix=prefix, dir=temporary))
    try:
        def read_report(filename, *, width=None, motion=None, query='', title=None, attribute='data-result'):
            target = windows_path(HARNESSES / filename).replace('\\', '/')
            address = 'file:///' + quote(target, safe='/:') + query
            options = [f'--window-size={width},600'] if width else []
            if motion:
                options.extend([f'--force-prefers-reduced-motion={motion}', '--virtual-time-budget=30000'])
            elif attribute == 'data-report':
                options.append('--virtual-time-budget=2600')
            instance = Path(tempfile.mkdtemp(dir=profile))
            result = subprocess.run([
                str(edge), '--headless', '--disable-gpu', '--no-first-run',
                '--no-default-browser-check', '--disable-extensions', *options,
                f'--user-data-dir={windows_path(instance)}', '--dump-dom', address,
            ], capture_output=True, text=True, timeout=30, check=True)
            pattern = rf'{attribute}="([^"]+)"' if title else r'<pre class="results" id="results">([^<]+)</pre>'
            match = re.search(pattern, result.stdout)
            if not match or (title and f'<title>{title}</title>' not in result.stdout):
                raise RuntimeError(f'Edge harness failed: {filename}{query} at {width}px')
            return json.loads(unescape(match.group(1)))

        return smoke(read_report)
    finally:
        remove_profile(profile, prefix)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--browser', choices=['edge', 'chromium'], default='edge')
    reports = chromium_smoke() if parser.parse_args().browser == 'chromium' else edge_smoke()
    print(json.dumps(reports))
