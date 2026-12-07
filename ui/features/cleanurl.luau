--!strict
-- A link without its tracking: the query parameters ad networks, newsletters and share buttons add to tell who
-- clicked (utm_source, fbclid, gclid, ...) are taken out; everything else stays as it is.
--   clean("https://a.b/c?id=7&utm_source=x#top") -> "https://a.b/c?id=7#top"

-- Whole names, and the prefixes a family of them shares.
local NAMES = {
	"fbclid", "gclid", "gclsrc", "dclid", "gbraid", "wbraid", "msclkid", "yclid", "twclid", "ttclid", "li_fat_id",
	"igshid", "igsh", "mc_cid", "mc_eid", "mkt_tok", "_hsenc", "_hsmi", "_ga", "_gl", "srsltid", "ref_src", "ref_url",
	"vero_id", "vero_conv", "oly_anon_id", "oly_enc_id", "s_cid", "spm", "scm", "trk", "si",
}
local PREFIXES = { "utm_", "pk_", "mtm_", "hsa_" }

local function tracking(name: string): boolean
	local low = string.lower(name)
	if table.find(NAMES, low) then
		return true
	end
	for _, prefix in PREFIXES do
		if string.sub(low, 1, #prefix) == prefix then
			return true
		end
	end
	return false
end

return function(url: string): string
	local head, query, fragment = string.match(url, "^([^?#]*)%??([^#]*)(.*)$")
	if not head or query == "" then
		return url
	end
	local kept = {}
	for pair in string.gmatch(query, "[^&]+") do
		if not tracking(string.match(pair, "^[^=]*") or pair) then
			table.insert(kept, pair)
		end
	end
	return head .. (if #kept > 0 then "?" .. table.concat(kept, "&") else "") .. fragment
end
