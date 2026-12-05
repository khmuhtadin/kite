---
name: site-shopee
description: Site knowledge for Shopee (shopee.co.id and regional sites shopee.sg, shopee.com.my, shopee.ph, shopee.co.th, shopee.vn, shopee.tw, shopee.com.br). Use when searching products, comparing prices and sellers, or managing a cart on Shopee inside Kite.
---

# Shopee

## Domains
- Use the user's country site; accounts and currencies are per country. Indonesia is `shopee.co.id` with Indonesian UI.

## URL patterns
- Search: `https://shopee.co.id/search?keyword=<query>`; pages `&page=1` (0-based, unverified).
- Sort: `&sortBy=sales` (best selling), `&sortBy=ctime` (newest), `&sortBy=price&order=asc|desc` (unverified; prefer the sort bar, then reuse the URL).
- Product: `https://shopee.co.id/<slug>-i.<shopid>.<itemid>` (also `/product/<shopid>/<itemid>`).
- Cart: `https://shopee.co.id/cart` (sign-in).

## UI text (Indonesian)
- Sort bar: "Terkait" relevance, "Terbaru" newest, "Terlaris" best selling, "Harga" price.
- "Terjual" sold, "Penilaian" ratings, "Stok", "Pengiriman" shipping, "Gratis Ongkir" free shipping.
- "Masukkan Keranjang" add to cart, "Beli Sekarang" buy now, "Checkout", "Buat Pesanan" place order.
- Seller badges: "Star", "Star+", "Mall".

## Reading
- Class names are obfuscated and change often. Target text and roles from the snapshot, not CSS.
- `text` on the search page gives name, price ("Rp"), sold count and location per card; results lazy-load on scroll.
- On the product page choose the variant before quoting a price; flash-sale prices have a countdown and may end.

## Endpoints
- Shopee's internal `/api/v4/...` endpoints require signed anti-bot headers. Do not call them; read the rendered page.

## Acting
- "Masukkan Keranjang" with the user's go-ahead. "Beli Sekarang", "Checkout", "Buat Pesanan" and payment need the user's approval in Kite.
- Never apply vouchers, coins or change address and payment methods without approval.

## Pitfalls
- Shopee often requires sign-in even to browse search, and shows a traffic verification page or captcha after rapid navigation. Ask the user to handle it; do not loop.
- "Iklan" / "Ad" marks sponsored items.
- "Rp1.250.000" uses dots as thousands separators. Price ranges ("Rp50.000 - Rp90.000") depend on variant.
- Shipping cost depends on the user's address; quote it separately.
