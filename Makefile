TARGETS := app run build format format-check lint test check

.PHONY: $(TARGETS)
$(TARGETS):
	$(MAKE) -C apps/desktop $@
