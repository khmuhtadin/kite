---
name: site-amazon
description: Site knowledge for Amazon shopping sites (amazon.com, amazon.co.uk, amazon.de, amazon.co.jp, amazon.in, amazon.ca, amazon.com.au and other regional domains). Use when searching, comparing products and prices, reading reviews, or managing a cart on Amazon inside Kite.
---

# Amazon

## Domains
- Use the regional domain the user shops on (check memory, then their tabs). Accounts, prices, stock and language differ per domain.
- amazon.co.jp and others may show local language; button text varies. Match by role and position, not only English labels.

## URL patterns
- Search: `https://www.amazon.com/s?k=<query>`; next page `&page=2`.
- Sort: `&s=price-asc-rank`, `price-desc-rank`, `review-rank`, `date-desc-rank` (relevance is default).
- Department: `&i=<alias>` e.g. `i=electronics` (aliases differ per domain, unverified).
- Product: `https://www.amazon.com/dp/<ASIN>` (10-char ID). Strip tracking params when sharing links.
- Reviews: `/product-reviews/<ASIN>` (may require sign-in).
- Cart: `/gp/cart/view.html`. Orders: `/gp/css/order-history` (sign-in).

## Reading search results
- Organic results are `div[data-component-type="s-search-result"]` with the ASIN in `data-asin`.
- Price text: `.a-price .a-offscreen`. Rating: aria-label like "4.5 out of 5 stars".
- Quick extraction with `eval`: map each result to {asin, title, price, rating, sponsored}.
- Results marked "Sponsored" are ads. Flag or skip them when the user asks for best value.

## Product page
- Title `#productTitle`, price in `#corePrice_feature_div` or the buy box, availability `#availability`.
- Variants (size, color) change price and ASIN; select the variant before quoting a price.
- Note seller and "Ships from" (third-party vs Amazon), delivery date, and whether price is per unit.

## Acting
- "Add to Cart" `#add-to-cart-button` is fine with the user's go-ahead. "Buy Now" `#buy-now-button` and "Place your order" spend money: always need the user's approval in Kite.
- Never change addresses, payment methods or subscriptions (Subscribe & Save, Prime) without explicit approval.

## Pitfalls
- Robot check or captcha page: stop and ask the user to solve it in the tab. Do not retry in a loop.
- Amazon's bot detection watches for sessions that jump straight to deep links. If search, product, cart or order URLs land on "Access Denied" or a robot check, start from the home page and click through like a person: header search box, result links, the page's own sort, filter and page links.
- A notice like "Access restricted ... unauthorized AI agent": do not click "Continue" past it. Tell the user Amazon blocked that step.
- Snapshots of whole pages are large: scope reads to `[data-component-type="s-search-results"]` (results) or `#activeCartViewForm` (cart). The checkout button sits outside the cart form: `input[name="proceedToRetailCheckout"]`.
- Orders, returns and invoices live under "Your Orders"; check the account name and delivery address in the header first. Order cards re-render when expanded, so snapshot again.
- Prices differ by delivery location; the "Deliver to" location affects results.
- Many rapid page loads trigger bot checks; read search pages with `text`/`eval` instead of opening every product.
- Selectors above are long-lived but not guaranteed; fall back to snapshot roles and visible text.
