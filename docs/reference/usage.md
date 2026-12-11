# Use Decision in VS Code

Install the integrated VSIX and complete [provider setup](../setup/providers.md) first.

## 1. Connect Decision

Sign in to Codex, select **OpenAI Decisions**, **TypeSafe Jev**, or **Custom provider**, then test and save the connection in **Connect Decision**. The credentials stay out of chat.

Save a separate key for each provider and switch without entering it again. Decision settings show both saved-key states. Enable **Use the other provider if needed** for one automatic fallback when the primary key is missing or a provider request fails. Fallback is off by default; enabling it permits eligible output to reach either provider. Failed evaluations keep the full output.

For a custom provider, choose the **OpenAI Decisions** or **TypeSafe Jev** JSON schema and enter the complete endpoint URL and model ID. Authentication supports a bearer API key, username and password, a named API-key header, or no authentication. HTTPS is required except for a local loopback endpoint. The provider must implement the selected decision schema. A standard chat-completions endpoint needs a compatible adapter. Custom connections use only their configured endpoint and do not use automatic fallback.

Custom connections can specify an exact response model when the server resolves an alias, and a public CA certificate for private HTTPS. See the [provider setup](../setup/providers.md#model-aliases-and-private-https).

<img src="../images/decision-connect-custom.png" width="760" alt="Custom connection form with endpoint, request and response models, public CA, JSON schema, and authentication fields">

<img src="../images/decision-connect.png" width="760" alt="Connect Decision screen with an empty API key field">

## 2. Turn Decision on or off

Click **decision** in the composer. Each thread remembers its choice. Eligible output is sent to the selected provider while Decision is enabled.

<img src="../images/decision-toggle.png" width="620" alt="Decision on/off button on the Codex composer toolbar">

When Decision is enabled and connected, its indicator is green. An idle thread shows only the connection status. The tooltip adds counts and recent actions as work occurs. Amber means the API check is in progress. Red indicates a confirmed problem and the tooltip gives its reason.

<img src="../images/decision-activity.png" width="900" alt="Current composer tooltip showing two API requests, fourteen skipped outputs, and a normal short-output skip">

## 3. Adjust the details

Open **Codex settings → Decision** to choose **Monitor** (keep full output) or **Filter** (shorten approved output). Manage the relevance cutoff, API key, and log retention here. Settings apply to all sessions.

<img src="../images/decision-settings-overview.png" width="760" alt="Decision settings showing activity, API key controls, and log retention">

## 4. Inspect a result

Open the **Decision** panel beside **Terminal** and **Output**. Blue rows mark proposed omissions; gold rows mark kept lines. Bars show relevance. Hover for excerpts and reasons.

<img src="../images/decision-panel.png" width="1000" alt="Decision panel showing 47 of 50 lines removed and the thread’s API call count">

Select **Latest** to see the last line evaluation. The upper-right corner of both tabs shows how many Decision API calls the selected thread made for filtering and advisory features.

When a supported test run fails, select **Triage failure** in **Latest**. Test Explorer shows the likely cause, review priority, and original failure text. [Failure triage details](failure-triage.md)

Select **Totals** to see which features made API calls in this thread. The breakdown includes output filtering, context ranking, patch and completion reviews, failure triage, and interruption recovery when used. Older assistance calls without a recorded purpose appear as **Unclassified assistance**. The output totals count evaluations, shortened outputs, and lines removed from prepared replacements. Previews count as evaluations. Incomplete history shows a lower bound (`≥`) or an unknown value (`—`).

On the Codex home screen, **Totals** shows calls made outside threads in this installation, including connection checks and assistance commands without a thread. Selecting a thread restores its own counts.

<img src="../images/decision-totals.png" width="1000" alt="Five API calls for one thread, including two for output filtering, two for patch review, and one for completion review">

Screenshots use synthetic, key-free data. Panel removals describe prepared hook output. See [measurement](../operations/measurement.md) for delivery limits.
