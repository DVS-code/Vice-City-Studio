"""Starts a Python plugin: run.py <the plugin's file> [its arguments]. Used by Vice City Studio."""
import os
import runpy
import sys

program = os.path.abspath(sys.argv[1])
folder = os.path.dirname(program)
# the plugin's own modules, packages it brings in "lib", and vcs.py beside this file
sys.path[:0] = [folder, os.path.join(folder, "lib"), os.path.dirname(os.path.abspath(__file__))]
sys.argv = [program] + sys.argv[2:]
runpy.run_path(program, run_name="__main__")
