#!/usr/bin/env bash
set -euo pipefail

# Publishes all Easy UI crates to crates.io in topological dependency order.
# Usage: ./scripts/publish.sh [--dry-run]

EXTRA_ARGS=("$@")

publish_crate() {
    local pkg="$1"
    echo "==> Publishing ${pkg}..."
    cargo publish -p "${pkg}" ${EXTRA_ARGS[@]+"${EXTRA_ARGS[@]}"}
    if [[ " ${EXTRA_ARGS[*]-} " != *" --dry-run "* ]]; then
        echo "Waiting 20s for crates.io index propagation..."
        sleep 20
    fi
}

publish_crate easy_ui_core
publish_crate easy_ui_image_macros
publish_crate easy_ui_i18n
publish_crate easy_ui_soft
publish_crate easy_ui_eg
publish_crate easy_ui_stm32_dma2d
publish_crate easy_ui_ra_dave2d
publish_crate easy_ui_wgpu
publish_crate easy_ui_ttf
publish_crate easy_ui_image
publish_crate easy_ui
publish_crate easy_ui_fontgen

echo "==> All crates published successfully!"
