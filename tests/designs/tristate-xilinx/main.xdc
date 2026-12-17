# Digilent Arty A7-35T: 100 MHz clock and two PMOD JA pins.
set_property -dict { PACKAGE_PIN E3 IOSTANDARD LVCMOS33 } [get_ports {clk}]
set_property -dict { PACKAGE_PIN G13 IOSTANDARD LVCMOS33 PULLUP true } [get_ports {scl}]
set_property -dict { PACKAGE_PIN B11 IOSTANDARD LVCMOS33 PULLUP true } [get_ports {sda}]
