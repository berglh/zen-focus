#!/usr/bin/env python3
"""Plot the V/F curve from a vf_sweep CSV.

    python3 plot_vf.py vf_sweep.csv -o curve.svg
    python3 plot_vf.py vf_sweep.csv -o curve.svg --tref 50 --dvdt 1.5
"""
import argparse
import pandas as pd
import plotly.graph_objects as go

def main():
    p = argparse.ArgumentParser(description=__doc__,
                                formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("csv", help="input CSV from vf_sweep.py")
    p.add_argument("-o", "--output", default="vf_curve.svg")
    p.add_argument("--tref", type=float, default=50.0,
                   help="reference temperature for normalisation (°C, default 50)")
    p.add_argument("--dvdt", type=float, default=1.5,
                   help="dV/dT coefficient (mV/°C, default 1.5)")
    p.add_argument("--label-natural", default="Measured V/F",
                   help="legend label for the natural curve")
    p.add_argument("--label-normalised", default="Normalised (50 °C)",
                   help="legend label for the temperature-normalised curve")
    a = p.parse_args()

    df = pd.read_csv(a.csv)
    hit = df[(df.hit == 1) & (df.loaded == 1)].copy()
    if hit.empty:
        raise SystemExit("no hit+loaded rows in CSV")

    # One point per frequency: mean of loaded cores
    curve = hit.groupby("freq_target")[["v", "t"]].mean().reset_index().sort_values("freq_target")
    # Min for the curve instead of mean
    #curve = hit.groupby("freq_target")[["v", "t"]].median().reset_index().sort_values("freq_target")
    # Median instead of mean for the curve
    #curve = hit.groupby("freq_target")[["v", "t"]].median().reset_index().sort_values("freq_target")

    # Temperature normalisation: V_norm = V - (T - T_ref) * dV/dT
    curve["v_norm"] = curve["v"] - (curve["t"] - a.tref) * a.dvdt / 1000.0

    fig = go.Figure()
    fig.add_trace(go.Scatter(
        x=curve["freq_target"], y=curve["v"],
        mode="lines+markers",
        name=a.label_natural,
        line=dict(width=2),
        marker=dict(size=5),
    ))
    fig.add_trace(go.Scatter(
        x=curve["freq_target"], y=curve["v_norm"],
        mode="lines+markers",
        name=a.label_normalised,
        line=dict(width=2, dash="dash"),
        marker=dict(size=5),
    ))

    fig.update_layout(
        template="plotly_dark",
        width=1600, height=900,
        xaxis_title="Frequency (MHz)",
        yaxis_title="VDDCR_CPU (V)",
        title="V/F Curve",
        legend=dict(orientation="h", yanchor="bottom", y=1.02, xanchor="right", x=1),
    )
    fig.write_image(a.output, scale=2)
    print(f"wrote {a.output}")

if __name__ == "__main__":
    main()
