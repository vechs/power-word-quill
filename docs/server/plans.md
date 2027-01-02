# Plan and usage

The managed billing plugin supplies this page when the server offers it. The examples below show different **synthetic accounts**. Names, prices, usage, storage limits and dates are test data. Check the signed-in account for actual terms.

## Where to look

On a managed server, open your avatar menu and choose **Plan and usage**, or open **Preferences → Plan** in the hybrid browser. Check storage, owned campaigns and remaining AI allowances. The page updates when the server confirms your subscription change. If you miss a notification, the open page checks again after two seconds, then less often. Choose the circular arrow (**Refresh**) for an immediate check. Self-hosted users do not need a billing account.

[![Managed test account showing a grace period, storage warning, campaign count and available plans](../images/plan-browser.png)](../images/plan-browser.png)

On a managed server, desktop **Preferences → Plan and usage** shows your subscription status, storage, owned campaigns and monthly AI allowances. Check the coverage, trial or cancellation date in UTC. An overdue payment can have a separate grace deadline. Open the browser to update your payment method. If available, it also shows storage by category and the next AI reset time in UTC. Use **Refresh** for a new snapshot or **Back** to resume editing Preferences.

[![Desktop account with active coverage, storage categories and a monthly budget](../images/plan-desktop.png)](../images/plan-desktop.png)

## Before changing plans

Only campaigns you own count toward the ownership limit. Joining another GM’s campaign does not consume a slot. Storage and AI budgets are separate. If the page shows **Not included**, check whether the server offers the service on a different tier.

A lower plan shows **Over limit** with the amount above each proposed allowance and **Not included** for services you would lose. The storage and campaign comparison excludes monthly usage. A downgrade leaves content in place but can block further uploads or creation until you meet the new limits.

Use **Compare plans** to jump to available alternatives without starting checkout. The shortcut appears when the server offers at least one other plan. Compare **Monthly** and **Annual** when both options are available. Prices are for the displayed period. A sandbox offer is for testing only. Use **Upgrade** or **Downgrade** and confirm the final price and selection on Stripe. When the server omits pricing, use **View pricing** or open the offer to check the price before purchase. Existing subscribers can change or cancel their plan through **Manage subscription**. If payment is overdue, choose **Update payment method**. Save or cancel any outstanding preference edits before opening Stripe.

[![Mobile browser plan with a payment notice and monthly and annual tabs](../images/plan-phone.png)](../images/plan-phone.png)

## Check the result

Choose **Manage account in browser** on desktop or **Plan and usage** in Android appearance settings to change your subscription. The browser receives no app credentials. Sign in there if needed and check the account shown before changing your plan.

After returning from payment, look for the new plan and limits on this page. If the old plan remains, refresh and verify the account before starting another checkout. Do not repeat a purchase to force an update. Ask the operator to check the provider connection if the account does not update.

For administrators, see [how the account plugin is configured](plugins.md#declare-a-dashboard) and [managed intelligence allowances](operations.md#managed-intelligence-allowances).
