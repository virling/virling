-- Re-read recent payments of providers whose sync now reports a plan, so stored payments get one.
UPDATE integrations SET sync_cursor = NULL
WHERE provider IN ('stripe', 'polar', 'lemonsqueezy', 'paddle', 'shopify', 'woocommerce');
