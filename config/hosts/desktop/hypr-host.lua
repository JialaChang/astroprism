-- Desktop-specific Hyprland values.
return {
	gaps_out = 20,
	-- Extra processes to autostart on this host.
	autostart = {
		-- Gamma/temperature daemon that group/display's two bar controls drive.
		"hyprsunset -t 6500",
	},
}
