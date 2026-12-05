---
name: site-tokopedia
description: Site knowledge for Tokopedia (tokopedia.com), Indonesian marketplace. Use when searching products, comparing prices, sellers and ratings, or managing a cart on Tokopedia inside Kite.
---

# Tokopedia

## URL patterns
- Search: `https://www.tokopedia.com/search?st=product&q=<query>`.
- Sort with `ob=` (third-party documented, unverified): `3` lowest price, `4` highest price, `5` most reviews, `9` newest, `23` relevance.
- Price range: use the on-page "Harga Minimum" / "Harga Maksimum" filters, then reuse the URL.
- Product: `https://www.tokopedia.com/<shop-slug>/<product-slug>`. Shop: `https://www.tokopedia.com/<shop-slug>`.
- Cart: `https://www.tokopedia.com/cart` (sign-in).

## UI text (Indonesian)
- "Urutkan" sort, "Harga Terendah" lowest price, "Terbaru" newest, "Ulasan" reviews.
- "Terjual" units sold (e.g. "100+ terjual"), "Stok" stock, "Pengiriman" shipping, "Dikirim dari" ships from.
- "Beli Langsung" buy now, "+ Keranjang" add to cart, "Lihat Semua" see all, "Kurir" courier.
- Badges: "Mall" / "Official Store" and "Power Merchant" indicate seller tier.

## Reading
- Class names are obfuscated and change often. Some `data-testid` attributes exist but are not stable; target by visible text and roles in the snapshot.
- For a list, `text` the search page and parse name, price ("Rp"), rating, sold count and city per product.
- Results lazy-load: `scroll` to the bottom and read again for more.
- On a product page, pick the variant ("Pilih varian") before quoting the price; check shop rating and location.

## Acting
- "+ Keranjang" with the user's go-ahead. "Beli Langsung", "Bayar" (pay) and choosing payment need the user's approval in Kite.
- Do not change the shipping address or payment methods without explicit approval.

## Pitfalls
- Prices are in Rupiah with dot thousands separators: "Rp1.250.000" is 1,250,000.
- "Iklan" or "Ad" marks sponsored listings; flag them when ranking by value.
- Shipping cost depends on the user's address and courier; quote item price and shipping separately.
- Tokopedia is merged with TikTok Shop; checkout and promo flows can change. Re-snapshot if the page looks different.
- Login walls and OTP prompts: ask the user to sign in in the tab. Never handle OTP codes for them.
