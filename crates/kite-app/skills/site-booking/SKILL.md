---
name: site-booking
description: Site knowledge for Booking.com (booking.com). Use when searching hotels or stays, comparing prices and reviews, or preparing a reservation on Booking.com inside Kite.
---

# Booking.com

## URL patterns
- Search (skip the form):
  `https://www.booking.com/searchresults.html?ss=<destination>&checkin=2026-12-20&checkout=2026-12-23&group_adults=2&no_rooms=1&group_children=0`
  - Children: `group_children=2&age=5&age=9` (one `age` per child).
  - Currency: `&selected_currency=USD`. Language: `&lang=en-gb`.
  - Sort and filters (`order=price`, `nflt=...`) are unverified; prefer the on-page "Sort by" and filter controls, then reuse the resulting URL.
- Property page: `https://www.booking.com/hotel/<cc>/<slug>.html` with the same date and guest params appended.
- These parameter names are widely used but not officially documented; check the dates and guests shown on the page after loading.

## Reading results
- Property cards use `data-testid="property-card"`; inside, `title`, `price-and-discounted-price`, `review-score`, `distance` testids (testid names other than property-card unverified).
- Use `eval` to collect name, price, score, review count, distance and link per card, or `text` for a quick read.
- Results load more on scroll or via a "Load more results" button.
- Prices may be per night or for the whole stay, and may exclude taxes and fees. Read the small print on the card.

## Property page
- Check the room table: room type, beds, cancellation ("Free cancellation" until a date), "No prepayment", breakfast, and total price.
- Reviews: open the reviews section and read the score breakdown and recent reviews.

## Acting
- "Reserve" / "I'll reserve" leads to a guest details form and payment: entering card details and "Complete booking" need the user's approval in Kite. Never type card numbers yourself.
- Genius or member prices need the user signed in; tell them instead of assuming the lower price.

## Pitfalls
- Popups (sign-in prompt, cookie banner, date picker) can cover results; close them with their close button (aria-label usually starts with "Dismiss" or "Close").
- Prices change with currency, dates and occupancy. Always quote with dates, guests and currency.
- Heavy automated browsing can trigger a bot challenge; ask the user to solve it, do not retry in a loop.
- Hotel names on cards can link to sponsored placements ("Ad"); note them.
