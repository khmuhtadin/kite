local clean = require("./cleanurl")

test("tracking parameters go, the rest stays in order", function()
	expect(clean("https://a.b/c?id=7&utm_source=x&page=2&fbclid=abc#top")).to_be("https://a.b/c?id=7&page=2#top")
end)

test("a link with only tracking loses its question mark", function()
	expect(clean("https://a.b/c?utm_medium=email&gclid=1")).to_be("https://a.b/c")
	expect(clean("https://youtu.be/abc?si=xyz")).to_be("https://youtu.be/abc")
end)

test("a link without a query, or with none of them, is unchanged", function()
	expect(clean("https://a.b/c#x")).to_be("https://a.b/c#x")
	expect(clean("https://a.b/search?q=utm_source&simple=1")).to_be("https://a.b/search?q=utm_source&simple=1")
end)
