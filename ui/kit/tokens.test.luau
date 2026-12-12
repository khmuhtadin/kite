local T = require("./tokens")

test("browser typography follows Appearance across themes and densities", function()
	for _, size in { 11, 18, 13 } do
		for _, kind in { "light", "dark" } do
			for _, density in { "comfortable", "compact" } do
				T.apply({ kind = kind, text_size = size, density = density })
				expect(T.type.body.size).to_be(size)
				expect(T.type.tab.size).to_be(size)
				expect(T.type.label.size).to_be(size)
				expect(T.type.small.size < size).to_be(true)
				expect(T.type.caps.size >= 10).to_be(true)
				expect(T.type.chat.size > size).to_be(true)
				expect(T.font.sans).to_be("sans-serif")
				expect(T.font.display).to_be(T.font.sans)
				expect(T.theme["font.sans"]).to_be(T.font.sans)
				expect(T.theme["font.mono"]).to_be("monospace")
				expect(T.font.mono).to_be(T.theme["font.mono"])
				expect(T.font.brand).to_be("Urbanist")
			end
		end
	end
end)
